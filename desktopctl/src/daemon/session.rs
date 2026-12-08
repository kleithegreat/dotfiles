//! Owns the session-restore state and records the running session.

use crate::{
    daemon::{SubsystemHealth, hypr_events::HyprEvent, lock_mutex, server::Events},
    session,
};
use futures_util::StreamExt;
use serde_json::Value;
use std::{
    mem,
    pin::Pin,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::{broadcast, watch},
    time::{Instant, MissedTickBehavior, Sleep},
};

const DEBOUNCE_DELAY: Duration = Duration::from_millis(500);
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
    let mut terminal_ticks = tokio::time::interval_at(
        Instant::now() + TERMINAL_POLL_PERIOD,
        TERMINAL_POLL_PERIOD,
    );
    terminal_ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut debounce: Option<Pin<Box<Sleep>>> = Some(Box::pin(tokio::time::sleep(DEBOUNCE_DELAY)));
    health.set_running("session recorder");

    loop {
        let has_terminals = written.as_ref().is_some_and(session::Recording::has_per_window);
        let should_record = tokio::select! {
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    return Ok(());
                }
                false
            }
            event = hypr_rx.recv() => match event {
                Ok(HyprEvent::Connected) | Err(broadcast::error::RecvError::Lagged(_)) => {
                    debounce = Some(Box::pin(tokio::time::sleep(DEBOUNCE_DELAY)));
                    false
                }
                Ok(HyprEvent::Line(line)) => {
                    if is_session_event(&line) {
                        debounce = Some(Box::pin(tokio::time::sleep(DEBOUNCE_DELAY)));
                    }
                    false
                }
                Err(broadcast::error::RecvError::Closed) => return Ok(()),
            },
            () = async {
                match debounce.as_mut() {
                    Some(sleep) => sleep.await,
                    None => std::future::pending().await,
                }
            } => {
                debounce = None;
                true
            }
            _ = terminal_ticks.tick(), if has_terminals && debounce.is_none() => true,
        };

        if !should_record {
            continue;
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
    line.starts_with("openwindow>>")
        || line.starts_with("closewindow>>")
        || line.starts_with("movewindow>>")
        || line.starts_with("movewindowv2>>")
        || line.starts_with("windowtitle>>")
        || line.starts_with("windowtitlev2>>")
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
