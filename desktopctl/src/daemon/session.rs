//! Owns the session-restore state and records the running session.

use crate::{
    daemon::{SubsystemHealth, hypr_events::HyprEvent, lock_mutex, server::Events},
    session,
};
use futures_util::StreamExt;
use serde_json::Value;
use std::{
    mem,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::{broadcast, watch},
    time::{Instant, MissedTickBehavior},
};

/// A change is recorded this long after it, however many more follow: titles
/// that animate would put off a look that waited for quiet.
const RECORD_DELAY: Duration = Duration::from_secs(1);
const TERMINAL_POLL_PERIOD: Duration = Duration::from_secs(15);

#[derive(Clone)]
pub struct SessionController {
    state: Arc<Mutex<session::State>>,
    events: Events,
}

impl SessionController {
    pub fn new(state: session::State, events: Events) -> Self {
        Self {
            state: Arc::new(Mutex::new(state)),
            events,
        }
    }

    pub fn status(&self) -> crate::Result<Value> {
        Ok(lock_mutex(&self.state, "session controller")?.status())
    }

    pub fn set_automatic(&self, automatic: bool) -> crate::Result<Value> {
        let mut state = lock_mutex(&self.state, "session controller")?;
        state.automatic = automatic;
        self.commit(&state)
    }

    /// Restoring consumes the saved windows, so a second request finds nothing
    /// to duplicate.
    pub fn restore(&self, if_automatic: bool) -> crate::Result<Value> {
        let (windows, status) = {
            let mut state = lock_mutex(&self.state, "session controller")?;
            if if_automatic && !state.automatic {
                return Ok(state.status());
            }
            let windows = mem::take(&mut state.last);
            (windows, self.commit(&state)?)
        };
        session::restore(&windows)?;
        Ok(status)
    }

    fn commit(&self, state: &session::State) -> crate::Result<Value> {
        state.persist()?;
        let status = state.status();
        self.events.publish("session.changed", status.clone());
        Ok(status)
    }
}

/// Write the window list down whenever it changes, until logind announces a
/// shutdown: windows that close after that are the system going down, not the
/// user, and the list from just before must be the one that survives.
pub async fn run(
    mut hypr_rx: broadcast::Receiver<HyprEvent>,
    halted: Arc<Mutex<bool>>,
    mut shutdown: watch::Receiver<bool>,
    health: SubsystemHealth,
) -> crate::Result<()> {
    let mut written: Option<session::Recording> = None;
    let mut looks = tokio::time::interval_at(Instant::now() + RECORD_DELAY, TERMINAL_POLL_PERIOD);
    looks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut changed = true;
    health.set_running("session recorder");

    loop {
        // What runs inside a terminal changes without a Hyprland event.
        let has_terminals = written.as_ref().is_some_and(session::Recording::has_per_window);
        tokio::select! {
            stopping = shutdown.changed() => {
                if stopping.is_err() || *shutdown.borrow() {
                    return Ok(());
                }
                continue;
            }
            event = hypr_rx.recv() => {
                let relevant = match event {
                    Ok(HyprEvent::Line(line)) => is_session_event(&line),
                    Ok(HyprEvent::Connected) | Err(broadcast::error::RecvError::Lagged(_)) => true,
                    Err(broadcast::error::RecvError::Closed) => return Ok(()),
                };
                if relevant && !changed {
                    changed = true;
                    looks.reset_after(RECORD_DELAY);
                }
                continue;
            }
            _ = looks.tick(), if changed || has_terminals => changed = false,
        }

        let halted = Arc::clone(&halted);
        let prev = written.clone();
        if let Some(next) = tokio::task::spawn_blocking(move || -> crate::Result<Option<session::Recording>> {
            let Ok(recording) = session::record() else {
                return Ok(None);
            };
            // Held across the write, so no look outlives the announcement.
            let halted = lock_mutex(&halted, "session halt")?;
            if *halted || prev.as_ref() == Some(&recording) {
                return Ok(None);
            }
            session::persist_recording(&recording)?;
            Ok(Some(recording))
        }).await?? {
            written = Some(next);
        }
    }
}

fn is_session_event(line: &str) -> bool {
    ["openwindow>>", "closewindow>>", "movewindow>>", "windowtitle>>"]
        .iter()
        .any(|event| line.starts_with(event))
}

#[zbus::proxy(
    interface = "org.freedesktop.login1.Manager",
    default_service = "org.freedesktop.login1",
    default_path = "/org/freedesktop/login1"
)]
pub(crate) trait Login {
    fn inhibit(&self, what: &str, who: &str, why: &str, mode: &str) -> zbus::Result<zbus::OwnedFd>;

    #[zbus(signal)]
    fn prepare_for_sleep(&self, start: bool) -> zbus::Result<()>;

    #[zbus(signal)]
    fn prepare_for_shutdown(&self, start: bool) -> zbus::Result<()>;
}

/// Halt the recorder on logind's shutdown announcement, holding the shutdown
/// back with a delay lock until it has. Helium and Code close their windows on
/// the same announcement, so a fresh look then would already miss them.
pub async fn halt_on_shutdown(
    halted: Arc<Mutex<bool>>,
    system_bus: Option<zbus::Connection>,
    mut shutdown: watch::Receiver<bool>,
    health: crate::daemon::SubsystemHealth,
) -> crate::Result<()> {
    let Some(connection) = system_bus else {
        health.set_degraded("session shutdown watch", "system D-Bus unavailable");
        return Ok(());
    };
    let login = LoginProxy::new(&connection).await?;
    let mut announcements = login.receive_prepare_for_shutdown().await?;
    health.set_running("session shutdown watch");
    let inhibit = || {
        login.inhibit(
            "shutdown",
            "desktopctl",
            "Recording the window session",
            "delay",
        )
    };
    let mut _delay = Some(inhibit().await?);

    loop {
        let start = tokio::select! {
            announcement = announcements.next() => match announcement {
                Some(announcement) => announcement.args()?.start,
                None => return Ok(()),
            },
            _ = shutdown.changed() => return Ok(()),
        };
        *lock_mutex(&halted, "session halt")? = start;
        // A cancelled shutdown resumes recording and needs the lock back.
        _delay = match start {
            true => None,
            false => Some(inhibit().await?),
        };
    }
}
