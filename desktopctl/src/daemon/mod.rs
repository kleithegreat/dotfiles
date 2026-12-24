pub mod airdrop;
pub mod airpods;
pub mod bridge;
pub mod brightness;
pub mod focus;
pub mod hypr;
pub mod hypr_events;
pub mod monitors;
pub mod night_light;
pub mod oom;
pub mod power;
pub mod server;
pub mod session;
pub mod solar;
pub mod theme;

use serde::Serialize;
use std::{
    collections::BTreeMap,
    io,
    sync::{Arc, Mutex, MutexGuard},
    time::Instant,
};
use tokio::{
    runtime::Builder,
    signal::unix::{SignalKind, signal},
    sync::watch,
    task::JoinSet,
};

pub(crate) fn lock_mutex<'a, T>(mutex: &'a Mutex<T>, label: &str) -> crate::Result<MutexGuard<'a, T>> {
    mutex
        .lock()
        .map_err(|_| io::Error::other(format!("{label} lock poisoned")).into())
}

#[derive(Clone, Default)]
pub struct SnapshotSlot(Arc<Mutex<Option<serde_json::Value>>>);

impl SnapshotSlot {
    pub fn latest(&self) -> Option<serde_json::Value> {
        self.0.lock().ok()?.clone()
    }

    pub fn store(&self, value: serde_json::Value) {
        if let Ok(mut guard) = self.0.lock() {
            *guard = Some(value);
        }
    }
}

pub(crate) async fn bluez_objects_proxy(
    connection: &zbus::Connection,
) -> zbus::Result<zbus::fdo::ObjectManagerProxy<'static>> {
    zbus::fdo::ObjectManagerProxy::builder(connection)
        .destination("org.bluez")
        .path("/")
        .build()
        .await
}

#[derive(Debug, Clone, Serialize)]
pub struct SubsystemState {
    pub state: &'static str,
    pub last_error: Option<String>,
    pub restarts: u64,
    pub updated_at: i64,
}

#[derive(Clone)]
pub struct SubsystemHealth {
    inner: Arc<Mutex<BTreeMap<&'static str, SubsystemState>>>,
    events: server::Events,
}

impl SubsystemHealth {
    pub fn new(events: server::Events) -> Self {
        Self {
            inner: Arc::new(Mutex::new(BTreeMap::new())),
            events,
        }
    }

    pub fn set_running(&self, name: &'static str) {
        self.update(name, |entry| {
            let recovered = entry.as_ref().is_some_and(|prev| prev.state == "degraded");
            let restarts =
                entry.as_ref().map_or(0, |prev| prev.restarts) + if recovered { 1 } else { 0 };
            SubsystemState {
                state: "running",
                last_error: None,
                restarts,
                updated_at: chrono::Utc::now().timestamp(),
            }
        });
    }

    pub fn set_degraded(&self, name: &'static str, error: impl Into<String>) {
        let error = error.into();
        self.update(name, |entry| SubsystemState {
            state: "degraded",
            last_error: Some(error),
            restarts: entry.as_ref().map_or(0, |prev| prev.restarts),
            updated_at: chrono::Utc::now().timestamp(),
        });
    }

    pub fn set_stopped(&self, name: &'static str) {
        self.update(name, |entry| {
            let restarts = entry.as_ref().map_or(0, |prev| prev.restarts);
            let last_error = entry.and_then(|prev| prev.last_error);
            SubsystemState {
                state: "stopped",
                last_error,
                restarts,
                updated_at: chrono::Utc::now().timestamp(),
            }
        });
    }

    pub fn snapshot(&self) -> BTreeMap<&'static str, SubsystemState> {
        self.inner
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    fn update(
        &self,
        name: &'static str,
        build: impl FnOnce(Option<SubsystemState>) -> SubsystemState,
    ) {
        let snapshot = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            let prev = guard.get(name).cloned();
            let next = build(prev.clone());
            let changed = prev
                .as_ref()
                .is_none_or(|p| p.state != next.state || p.last_error != next.last_error);
            guard.insert(name, next);
            if !changed {
                return;
            }
            guard.clone()
        };
        if let Ok(value) = serde_json::to_value(snapshot) {
            self.events
                .publish("daemon.changed", serde_json::json!({ "subsystems": value }));
        }
    }
}

pub fn run() -> crate::Result<()> {
    // owly-airdrop reports why a phone's connection ended only through tracing.
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "warn,desktopctl=info,owly_airdrop=debug".into()),
        )
        .with_ansi(false)
        .without_time()
        .with_writer(std::io::stderr)
        .init();
    Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?
        .block_on(run_async())
}

async fn run_async() -> crate::Result<()> {
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let events = server::Events::new();
    let health = SubsystemHealth::new(events.clone());
    let hypr_events = hypr_events::HyprEvents::new();
    let panel_hz: monitors::SharedPanelHz = Arc::new(Mutex::new(None));
    let resolver = Arc::new(focus::DesktopResolver::load());
    let system_bus = match zbus::Connection::system().await {
        Ok(connection) => Some(connection),
        Err(error) => {
            tracing::warn!(error = %error, "system D-Bus unavailable; bus-backed services degraded");
            None
        }
    };

    let theme = theme::ThemeController::spawn(events.clone());
    let night_light = night_light::Controller::new(theme.clone(), events.clone());
    let hypr = hypr::HyprController::new(events.clone(), Arc::clone(&panel_hz));
    crate::session::unpark(&crate::session::whole_app_classes());
    let session = session::SessionController::new(
        crate::session::load_state().unwrap_or_else(|error| {
            tracing::warn!(error = %error, "session state unreadable, starting empty");
            Default::default()
        }),
        events.clone(),
    );

    let mut auxiliary = JoinSet::new();
    macro_rules! spawn_aux {
        ($name:literal, $fut:expr) => {{
            let fut = $fut;
            auxiliary.spawn(async move { ($name, fut.await) });
        }};
    }

    spawn_aux!("hypr-events", {
        let hypr_events = hypr_events.clone();
        let shutdown_rx = shutdown_rx.clone();
        let health = health.clone();
        async move {
            hypr_events::run(hypr_events, shutdown_rx, health).await;
            Ok(())
        }
    });

    let attributed_class = Arc::new(Mutex::new(String::new()));
    let focus_state = SnapshotSlot::default();
    spawn_aux!(
        "focus tracker",
        focus::run(
            hypr_events.subscribe(),
            focus::FocusContext {
                attributed_class: Arc::clone(&attributed_class),
                focus_state: focus_state.clone(),
                resolver: Arc::clone(&resolver),
                events: events.clone(),
                system_bus: system_bus.clone(),
            },
            shutdown_rx.clone(),
            health.clone(),
        )
    );

    let power_history = SnapshotSlot::default();
    if let Some(sources) = power::Sources::discover() {
        let context = power::PowerContext {
            attributed_class,
            resolver,
            panel_hz: Arc::clone(&panel_hz),
            history: power_history.clone(),
            events: events.clone(),
            system_bus: system_bus.clone(),
        };
        spawn_aux!(
            "power sampler",
            power::run(sources, context, shutdown_rx.clone(), health.clone())
        );
    }

    spawn_aux!(
        "monitor watcher",
        monitors::run(
            hypr_events.subscribe(),
            hypr.clone(),
            theme.clone(),
            Arc::clone(&panel_hz),
            shutdown_rx.clone(),
            health.clone(),
        )
    );

    {
        let halted = Arc::new(Mutex::new(false));
        spawn_aux!(
            "session shutdown watch",
            session::halt_on_shutdown(
                Arc::clone(&halted),
                system_bus.clone(),
                shutdown_rx.clone(),
                health.clone(),
            )
        );
        spawn_aux!(
            "session recorder",
            session::run(
                hypr_events.subscribe(),
                halted,
                shutdown_rx.clone(),
                health.clone(),
            )
        );
    }

    spawn_aux!(
        "solar scheduler",
        solar::run(
            night_light.clone(),
            system_bus.clone(),
            shutdown_rx.clone(),
            health.clone(),
        )
    );

    let airdrop = airdrop::AirDropController::new(events.clone());
    spawn_aux!(
        "airdrop",
        airdrop::run(
            airdrop.clone(),
            system_bus.clone(),
            shutdown_rx.clone(),
            health.clone(),
        )
    );

    let airpods = airpods::AirPodsController::new(events.clone());
    spawn_aux!(
        "airpods watcher",
        airpods::run(
            airpods.clone(),
            system_bus.clone(),
            shutdown_rx.clone(),
            health.clone(),
        )
    );

    spawn_aux!(
        "kernel oom watcher",
        oom::run(shutdown_rx.clone(), health.clone())
    );

    spawn_aux!(
        "ssh bridge",
        bridge::run(shutdown_rx.clone(), health.clone())
    );

    let supervisor_health = health.clone();
    let supervisor = tokio::spawn(async move {
        while let Some(task) = auxiliary.join_next().await {
            report_auxiliary_exit(task, &supervisor_health);
        }
    });

    {
        let theme = theme.clone();
        match tokio::task::spawn_blocking(move || solar::boot_catch_up(&theme)).await {
            Ok(Err(error)) => tracing::warn!(error = %error, "dark-hint boot catch-up failed"),
            Err(error) => tracing::warn!(error = %error, "dark-hint boot catch-up did not run"),
            Ok(Ok(())) => {}
        }
    }

    let mut server = tokio::spawn({
        let context = server::ServerContext {
            airdrop,
            airpods,
            night_light: night_light.clone(),
            theme: theme.clone(),
            hypr: hypr.clone(),
            session,
            brightness: brightness::BrightnessController::new(events.clone()),
            power: power_history,
            focus: focus_state,
            health: health.clone(),
            started_at: Instant::now(),
            events: events.clone(),
        };
        let shutdown_rx = shutdown_rx.clone();
        async move { server::run(context, shutdown_rx).await }
    });

    let mut sigterm = signal(SignalKind::terminate())?;
    let mut sigint = signal(SignalKind::interrupt())?;
    let mut server_failure = None;

    tokio::select! {
        _ = sigterm.recv() => {}
        _ = sigint.recv() => {}
        result = &mut server => {
            server_failure = Some(server_exit_error(result));
        }
    }

    let _ = shutdown_tx.send(true);
    let _ = supervisor.await;

    match server_failure {
        Some(error) => Err(error),
        None => match server.await {
            Ok(result) => result,
            Err(error) => {
                Err(io::Error::other(format!("socket server task join failed: {error}")).into())
            }
        },
    }
}

/// The server stopping on its own is always fatal — nothing else keeps the
/// daemon useful — so the process exits and the unit's `Restart=on-failure`
/// brings it back.
fn server_exit_error(
    result: Result<crate::Result<()>, tokio::task::JoinError>,
) -> Box<dyn std::error::Error + Send + Sync> {
    match result {
        Ok(Ok(())) => io::Error::other("socket server exited unexpectedly").into(),
        Ok(Err(error)) => error,
        Err(error) => io::Error::other(format!("socket server task join failed: {error}")).into(),
    }
}

/// Auxiliary failures are reported and survived. Under the user unit this
/// reaches the journal, which is the only place it would otherwise be lost.
fn report_auxiliary_exit(
    task: Result<(&'static str, crate::Result<()>), tokio::task::JoinError>,
    health: &SubsystemHealth,
) {
    match task {
        Ok((name, Ok(()))) => {
            tracing::info!(subsystem = name, "auxiliary task exited");
            health.set_stopped(name);
        }
        Ok((name, Err(error))) => {
            tracing::error!(subsystem = name, error = %error, "auxiliary task failed");
            health.set_degraded(name, error.to_string());
        }
        Err(error) => tracing::error!(error = %error, "auxiliary task join failed"),
    }
}
