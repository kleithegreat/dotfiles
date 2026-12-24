use crate::{
    daemon::{
        SnapshotSlot, SubsystemHealth, hypr_events::HyprEvent, server::Events, session::LoginProxy,
    },
    hypr, paths,
};
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveTime, TimeZone};
use futures_util::{Stream, StreamExt, stream};
use rusqlite::{Connection, params};
use serde::Serialize;
use std::{
    collections::HashMap,
    fs,
    os::fd::{FromRawFd, OwnedFd},
    path::Path,
    pin::Pin,
    sync::{Arc, Mutex},
    time::{Duration as StdDuration, Instant},
};
use tokio::{
    io::unix::AsyncFd,
    sync::{broadcast, watch},
    time::MissedTickBehavior,
};

const LOCKED_CLASS: &str = "__locked__";
const EXCLUDED_CLASSES: [&str; 3] = ["", "Desktop", "Quickshell"];
const FLUSH_PERIOD: StdDuration = StdDuration::from_secs(30);
/// How long hyprlock gets to start after logind asks for a lock.
const LOCK_SETTLE: StdDuration = StdDuration::from_secs(1);

#[zbus::proxy(
    interface = "org.freedesktop.login1.Session",
    default_service = "org.freedesktop.login1"
)]
trait LoginSession {
    #[zbus(signal)]
    fn lock(&self) -> zbus::Result<()>;

    #[zbus(signal)]
    fn unlock(&self) -> zbus::Result<()>;
}

#[zbus::proxy(
    interface = "org.freedesktop.login1.Manager",
    default_service = "org.freedesktop.login1",
    default_path = "/org/freedesktop/login1"
)]
trait LoginManager {
    fn get_session_by_pid(&self, pid: u32) -> zbus::Result<zbus::OwnedObjectPath>;
}

enum Signal {
    Locked(bool),
    Sleeping(bool),
}

async fn watch_session(
    system_bus: Option<&zbus::Connection>,
) -> Option<Pin<Box<dyn Stream<Item = Signal> + Send>>> {
    let connection = system_bus?;
    let login = LoginProxy::new(connection).await.ok()?;
    let sleeps = login.receive_prepare_for_sleep().await.ok()?;

    let manager = LoginManagerProxy::new(connection).await.ok()?;
    let session_path = manager
        .get_session_by_pid(std::process::id())
        .await
        .ok()
        .unwrap_or_else(|| {
            zbus::OwnedObjectPath::try_from("/org/freedesktop/login1/session/auto")
                .expect("valid object path")
        });
    let session = LoginSessionProxy::builder(connection)
        .path(session_path)
        .build()
        .await
        .ok()?;
    let locks = session.receive_lock().await.ok()?;
    let unlocks = session.receive_unlock().await.ok()?;
    Some(Box::pin(
        stream::select(
            stream::select(
                locks.map(|_| Signal::Locked(true)),
                unlocks.map(|_| Signal::Locked(false)),
            ),
            sleeps.filter_map(|sleep| async move {
                Some(Signal::Sleeping(sleep.args().ok()?.start))
            }),
        )
        .fuse(),
    ))
}

/// Readable once hyprlock exits: it sends logind no Unlock.
async fn watch_hyprlock() -> Option<AsyncFd<OwnedFd>> {
    let hyprlock = tokio::task::spawn_blocking(|| crate::proc_util::find_processes("hyprlock").next())
        .await
        .ok()??;
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, hyprlock.pid as libc::pid_t, 0 as libc::c_uint) };
    if fd < 0 {
        return None;
    }
    let fd = unsafe { OwnedFd::from_raw_fd(fd as i32) };
    // OwnedFd holds the descriptor for the lifetime of AsyncFd.
    unsafe { AsyncFd::register(fd) }.ok()
}

type Totals = HashMap<(NaiveDate, String), i64>;

struct Tracker {
    active_class: String,
    locked: bool,
    last_tick: Instant,
    remainder: StdDuration,
    /// Credited but not yet in SQLite. Every total is the two added together.
    pending: Totals,
    last_published: Option<(NaiveDate, i64, String)>,
}

impl Tracker {
    fn new(active_class: String) -> Self {
        Self {
            active_class,
            locked: false,
            last_tick: Instant::now(),
            remainder: StdDuration::ZERO,
            pending: Totals::new(),
            last_published: None,
        }
    }

    fn credited(&self) -> &str {
        if self.locked {
            LOCKED_CLASS
        } else {
            &self.active_class
        }
    }

    /// Credits the monotonic time since the last call, split at midnight.
    fn credit(&mut self, now: &DateTime<Local>, instant: Instant) {
        let elapsed = self.remainder + instant.saturating_duration_since(self.last_tick);
        self.last_tick = instant;
        self.remainder = StdDuration::from_nanos(elapsed.subsec_nanos().into());
        if self.credited().is_empty() {
            return;
        }

        let seconds = elapsed.as_secs() as i64;
        let today = now.date_naive();
        let since_midnight = Local
            .from_local_datetime(&today.and_time(NaiveTime::MIN))
            .earliest()
            .map_or(seconds, |midnight| (*now - midnight).num_seconds());
        let of_today = seconds.min(since_midnight);
        let class = self.credited().to_owned();
        for (date, seconds) in [
            (today - Duration::days(1), seconds - of_today),
            (today, of_today),
        ] {
            if seconds > 0 {
                *self.pending.entry((date, class.clone())).or_insert(0) += seconds;
            }
        }
    }

    fn flush(&mut self, connection: &mut Connection) -> crate::Result<()> {
        let tx = connection.transaction()?;
        for ((date, class), seconds) in &self.pending {
            tx.prepare_cached(
                "INSERT INTO daily_totals (date, app_class, seconds) VALUES (?1, ?2, ?3)
                 ON CONFLICT(date, app_class) DO UPDATE SET seconds = seconds + excluded.seconds",
            )?
            .execute(params![date.to_string(), class, seconds])?;
        }
        tx.commit()?;
        self.pending.clear();
        Ok(())
    }

    fn publish(
        &mut self,
        connection: &Connection,
        ctx: &FocusContext,
        now: &DateTime<Local>,
    ) -> crate::Result<()> {
        if let Ok(mut shared) = ctx.attributed_class.lock()
            && *shared != self.credited()
        {
            *shared = self.credited().to_owned();
        }
        let current = current_label(&ctx.resolver, self.credited());
        let summary = build_summary(connection, &self.pending, &ctx.resolver, current, now)?;
        let key = (
            now.date_naive(),
            summary.total / 60,
            summary.current.clone(),
        );
        if self.last_published.as_ref() == Some(&key) {
            return Ok(());
        }
        let payload = serde_json::to_value(&summary)?;
        ctx.focus_state.store(payload.clone());
        ctx.events.publish("focus.changed", payload);
        self.last_published = Some(key);
        Ok(())
    }
}

fn is_counted_class(class_name: &str) -> bool {
    class_name != LOCKED_CLASS && !EXCLUDED_CLASSES.contains(&class_name)
}

pub struct FocusContext {
    pub attributed_class: Arc<Mutex<String>>,
    pub focus_state: SnapshotSlot,
    pub resolver: Arc<DesktopResolver>,
    pub events: Events,
    pub system_bus: Option<zbus::Connection>,
}

enum Change {
    Focus(String),
    Checkpoint { locked: bool },
}

/// `attributed_class` receives the class each second is credited to.
pub async fn run(
    mut hypr_rx: broadcast::Receiver<HyprEvent>,
    ctx: FocusContext,
    mut shutdown: watch::Receiver<bool>,
    health: SubsystemHealth,
) -> crate::Result<()> {
    let mut connection = init_db()?;
    let mut tracker = Tracker::new(active_class().await);
    let mut session = watch_session(ctx.system_bus.as_ref())
        .await
        .unwrap_or_else(|| Box::pin(stream::pending()));
    let mut hyprlock: Option<AsyncFd<OwnedFd>> = None;
    let mut ticks = tokio::time::interval(FLUSH_PERIOD);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        let change = tokio::select! {
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    break;
                }
                continue;
            }
            event = hypr_rx.recv() => match event {
                Ok(HyprEvent::Connected) | Err(broadcast::error::RecvError::Lagged(_)) => {
                    Change::Focus(active_class().await)
                }
                Ok(HyprEvent::Line(line)) => {
                    let Some(window) = line.strip_prefix("activewindow>>") else {
                        continue;
                    };
                    let class = window.split_once(',').map_or(window, |(class, _)| class);
                    if class == tracker.active_class {
                        continue;
                    }
                    Change::Focus(class.to_owned())
                }
                Err(broadcast::error::RecvError::Closed) => break,
            },
            Some(signal) = session.next() => match signal {
                Signal::Locked(locked) => {
                    hyprlock = None;
                    if locked {
                        ticks.reset_after(LOCK_SETTLE);
                    }
                    Change::Checkpoint { locked }
                }
                Signal::Sleeping(true) => Change::Checkpoint { locked: tracker.locked },
                Signal::Sleeping(false) => {
                    tracker.last_tick = Instant::now();
                    continue;
                }
            },
            () = async {
                match &hyprlock {
                    Some(exit) => drop(exit.readable().await),
                    None => std::future::pending().await,
                }
            } => {
                hyprlock = None;
                Change::Checkpoint { locked: false }
            }
            _ = ticks.tick() => {
                if hyprlock.is_none() {
                    hyprlock = watch_hyprlock().await;
                }
                Change::Checkpoint { locked: hyprlock.is_some() }
            }
        };

        let now = Local::now();
        let applied = tokio::task::block_in_place(|| {
            tracker.credit(&now, Instant::now());
            match change {
                Change::Focus(class) => tracker.active_class = class,
                Change::Checkpoint { locked } => {
                    tracker.locked = locked;
                    tracker.flush(&mut connection)?;
                }
            }
            tracker.publish(&connection, &ctx, &now)
        });
        match applied {
            Ok(()) => health.set_running("focus tracker"),
            Err(error) => {
                tracing::warn!(%error, "focus tracker tick failed");
                health.set_degraded("focus tracker", error.to_string());
            }
        }
    }

    tokio::task::block_in_place(|| {
        tracker.credit(&Local::now(), Instant::now());
        tracker.flush(&mut connection)
    })
}

fn current_label(resolver: &DesktopResolver, credited: &str) -> String {
    if credited == LOCKED_CLASS {
        "Locked".to_owned()
    } else if is_counted_class(credited) {
        resolver.resolve(credited).0
    } else {
        String::new()
    }
}

fn init_db() -> crate::Result<Connection> {
    let connection = crate::db::open_state_db()?;
    connection.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS daily_totals (
            date      TEXT NOT NULL,
            app_class TEXT NOT NULL,
            seconds   INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (date, app_class)
        );
        ",
    )?;

    Ok(connection)
}

fn build_summary(
    connection: &Connection,
    pending: &Totals,
    resolver: &DesktopResolver,
    current: String,
    now: &DateTime<Local>,
) -> crate::Result<Summary> {
    let today = now.date_naive();
    let week_start = today - Duration::days(today.weekday().num_days_from_monday().into());
    let prev_week_start = week_start - Duration::days(7);
    let month_start = today.with_day(1).expect("every month has a first day");
    let days = load_days(connection, pending, month_start.min(prev_week_start), today)?;
    let total = |date: NaiveDate| days.get(&date).map_or(0, |apps| apps.values().sum::<i64>());
    let totals_of = |start: NaiveDate| start.iter_days().take(7).map(total).collect::<Vec<_>>();
    let entries = |apps, limit| build_app_entries(apps, resolver, limit);
    let none = HashMap::new();

    let mut week_apps: HashMap<String, i64> = HashMap::new();
    let mut week = Vec::with_capacity(7);
    for date in week_start.iter_days().take(7) {
        let apps = days.get(&date).unwrap_or(&none);
        for (class, seconds) in apps {
            *week_apps.entry(class.clone()).or_insert(0) += seconds;
        }
        week.push(WeekEntry {
            date: date.to_string(),
            day: date.format("%a").to_string(),
            total: total(date),
            is_target: date == today,
            apps: entries(apps, 12),
        });
    }

    let padding = month_start.weekday().num_days_from_monday() as usize;
    let month = std::iter::repeat_n(None, padding)
        .chain(
            month_start
                .iter_days()
                .take_while(|date| date.month() == today.month())
                .map(|date| {
                    Some(MonthEntry {
                        date: date.to_string(),
                        total: total(date),
                        is_target: date == today,
                    })
                }),
        )
        .collect();

    Ok(Summary {
        last_updated: now.timestamp(),
        total: total(today),
        average: average_nonzero(&totals_of(week_start)),
        week_total: week_apps.values().sum(),
        prev_week_average: average_nonzero(&totals_of(prev_week_start)),
        week_range: format!(
            "{} - {}",
            week_start.format("%b %-d"),
            (week_start + Duration::days(6)).format("%b %-d")
        ),
        yesterday: total(today - Duration::days(1)),
        current,
        apps: entries(days.get(&today).unwrap_or(&none), usize::MAX),
        week_apps: entries(&week_apps, 15),
        week,
        month,
    })
}

/// Counted seconds per day and class, stored and pending alike.
fn load_days(
    connection: &Connection,
    pending: &Totals,
    from: NaiveDate,
    to: NaiveDate,
) -> crate::Result<HashMap<NaiveDate, HashMap<String, i64>>> {
    let mut days: HashMap<NaiveDate, HashMap<String, i64>> = HashMap::new();
    let mut add = |date, class: String, seconds: i64| {
        if is_counted_class(&class) {
            *days.entry(date).or_default().entry(class).or_insert(0) += seconds;
        }
    };
    let mut statement = connection.prepare_cached(
        "SELECT date, app_class, seconds FROM daily_totals WHERE date BETWEEN ?1 AND ?2",
    )?;
    let mut rows = statement.query([from.to_string(), to.to_string()])?;
    while let Some(row) = rows.next()? {
        add(row.get::<_, String>(0)?.parse()?, row.get(1)?, row.get(2)?);
    }
    for ((date, class), seconds) in pending {
        if (from..=to).contains(date) {
            add(*date, class.clone(), *seconds);
        }
    }
    Ok(days)
}

fn average_nonzero(totals: &[i64]) -> i64 {
    let days = totals.iter().filter(|total| **total > 0).count();
    round_half_even(totals.iter().sum(), days as i64)
}

fn build_app_entries(
    apps: &HashMap<String, i64>,
    resolver: &DesktopResolver,
    limit: usize,
) -> Vec<AppEntry> {
    let total: i64 = apps.values().sum();
    let mut sorted: Vec<_> = apps.iter().collect();
    sorted.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
    sorted
        .into_iter()
        .take(limit)
        .map(|(class, &seconds)| {
            let (name, icon) = resolver.resolve(class);
            AppEntry {
                class_name: class.clone(),
                name,
                icon,
                seconds,
                percent: round_half_even(seconds * 1000, total) as f64 / 10.0,
            }
        })
        .collect()
}

async fn active_class() -> String {
    tokio::task::spawn_blocking(hypr::active_window)
        .await
        .ok()
        .and_then(Result::ok)
        .map(|window| {
            if window.class.is_empty() {
                window.initial_class
            } else {
                window.class
            }
        })
        .unwrap_or_default()
}

fn round_half_even(numerator: i64, denominator: i64) -> i64 {
    if denominator == 0 {
        0
    } else {
        (numerator as f64 / denominator as f64).round_ties_even() as i64
    }
}

pub(crate) struct DesktopResolver {
    entries: HashMap<String, (String, String)>,
}

impl DesktopResolver {
    pub(crate) fn load() -> Self {
        let mut entries = HashMap::new();
        for data_dir in paths::xdg_data_dirs() {
            scan_desktop_dir(&data_dir.join("applications"), &mut entries);
        }

        Self { entries }
    }

    pub(crate) fn resolve(&self, window_class: &str) -> (String, String) {
        self.entries
            .get(&window_class.to_ascii_lowercase())
            .cloned()
            .unwrap_or_else(|| (window_class.to_owned(), String::new()))
    }
}

fn scan_desktop_dir(directory: &Path, entries: &mut HashMap<String, (String, String)>) {
    let Ok(read_dir) = fs::read_dir(directory) else {
        return;
    };

    for entry in read_dir.flatten() {
        let path = entry.path();
        if path.is_dir() {
            scan_desktop_dir(&path, entries);
            continue;
        }

        if path.extension().and_then(|ext| ext.to_str()) != Some("desktop") {
            continue;
        }

        parse_desktop_file(&path, entries);
    }
}

fn parse_desktop_file(path: &Path, entries: &mut HashMap<String, (String, String)>) {
    let Ok(contents) = fs::read_to_string(path) else {
        return;
    };

    let mut name = None;
    let mut icon = None;
    let mut startup_wm_class = None;
    let mut in_entry = false;

    for line in contents.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }

        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        if key == "Name" && name.is_none() {
            name = Some(value.to_owned());
        } else if key == "Icon" && icon.is_none() {
            icon = Some(value.to_owned());
        } else if key == "StartupWMClass" {
            startup_wm_class = Some(value.to_owned());
        }
    }

    let Some(name) = name else {
        return;
    };
    let icon = icon.unwrap_or_default();

    if let Some(startup_wm_class) = startup_wm_class {
        entries
            .entry(startup_wm_class.to_ascii_lowercase())
            .or_insert_with(|| (name.clone(), icon.clone()));
    }
    if let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) {
        entries
            .entry(stem.to_ascii_lowercase())
            .or_insert_with(|| (name, icon));
    }
}

#[derive(Serialize)]
struct Summary {
    last_updated: i64,
    total: i64,
    average: i64,
    week_total: i64,
    prev_week_average: i64,
    week_range: String,
    yesterday: i64,
    current: String,
    apps: Vec<AppEntry>,
    week_apps: Vec<AppEntry>,
    week: Vec<WeekEntry>,
    month: Vec<Option<MonthEntry>>,
}

#[derive(Serialize)]
struct AppEntry {
    #[serde(rename = "class")]
    class_name: String,
    name: String,
    icon: String,
    seconds: i64,
    percent: f64,
}

#[derive(Serialize)]
struct WeekEntry {
    date: String,
    day: String,
    total: i64,
    is_target: bool,
    apps: Vec<AppEntry>,
}

#[derive(Clone, Serialize)]
struct MonthEntry {
    date: String,
    total: i64,
    is_target: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{ScopedEnvVar, TempDir, env_lock};
    use chrono::TimeZone;

    fn test_db() -> Connection {
        let connection = Connection::open_in_memory().expect("in-memory sqlite db");
        connection
            .execute_batch(
                "CREATE TABLE daily_totals (
                    date      TEXT NOT NULL,
                    app_class TEXT NOT NULL,
                    seconds   INTEGER NOT NULL DEFAULT 0,
                    PRIMARY KEY (date, app_class)
                );",
            )
            .expect("create daily_totals");
        connection
    }

    fn insert_total(connection: &Connection, date: &str, app_class: &str, seconds: i64) {
        connection
            .execute(
                "INSERT INTO daily_totals (date, app_class, seconds) VALUES (?, ?, ?)",
                params![date, app_class, seconds],
            )
            .expect("insert daily total");
    }

    #[test]
    fn summary_serialization_matches_the_runtime_contract() {
        let summary = Summary {
            last_updated: 1_765_000_000,
            total: 3600,
            average: 1800,
            week_total: 3600,
            prev_week_average: 1200,
            week_range: "Jun 8 - Jun 14".to_owned(),
            yesterday: 1200,
            current: "Café".to_owned(),
            apps: vec![
                AppEntry {
                    class_name: "kitty".to_owned(),
                    name: "kitty".to_owned(),
                    icon: "kitty-icon".to_owned(),
                    seconds: 3000,
                    percent: 83.3,
                },
                AppEntry {
                    class_name: "single".to_owned(),
                    name: "Single".to_owned(),
                    icon: String::new(),
                    seconds: 3600,
                    percent: 100.0,
                },
                AppEntry {
                    class_name: "tiny".to_owned(),
                    name: "Tiny".to_owned(),
                    icon: String::new(),
                    seconds: 1,
                    percent: 0.0,
                },
                AppEntry {
                    class_name: "café".to_owned(),
                    name: "Café".to_owned(),
                    icon: String::new(),
                    seconds: 600,
                    percent: 0.0,
                },
            ],
            week_apps: Vec::new(),
            week: vec![WeekEntry {
                date: "2026-06-08".to_owned(),
                day: "Mon".to_owned(),
                total: 0,
                is_target: false,
                apps: Vec::new(),
            }],
            month: vec![
                None,
                Some(MonthEntry {
                    date: "2026-06-01".to_owned(),
                    total: 42,
                    is_target: true,
                }),
            ],
        };

        let rendered = serde_json::to_value(&summary).expect("summary should serialize");
        assert_eq!(rendered["total"], 3600);
        assert_eq!(rendered["current"], "Café");
        assert_eq!(rendered["apps"][0]["percent"], 83.3);
        assert_eq!(rendered["apps"][1]["percent"], 100.0);
        assert_eq!(rendered["apps"][2]["percent"], 0.0);
        assert_eq!(rendered["apps"][3]["percent"], 0.0);
        assert_eq!(rendered["month"][0], serde_json::Value::Null);
    }

    #[test]
    fn round_half_even_handles_ties_and_zero_denominator() {
        assert_eq!(round_half_even(5, 2), 2);
        assert_eq!(round_half_even(7, 2), 4);
        assert_eq!(round_half_even(99, 0), 0);
    }

    #[test]
    fn desktop_resolver_parses_desktop_entry_section_and_startup_wm_class() -> crate::Result<()> {
        let _lock = env_lock();
        let data_dir = TempDir::new("desktopctl-desktop-entries")?;
        let apps_dir = data_dir.path().join("applications/nested");
        fs::create_dir_all(&apps_dir)?;
        fs::write(
            apps_dir.join("org.example.Editor.desktop"),
            "[Desktop Entry]\nName=Example Editor\nIcon=editor-icon\nStartupWMClass=MyEditor\n[Desktop Action New]\nName=New Window\n",
        )?;
        let _xdg_dirs = ScopedEnvVar::set("XDG_DATA_DIRS", data_dir.path());
        let _xdg_home = ScopedEnvVar::set("XDG_DATA_HOME", data_dir.path().join("empty-home"));

        let resolver = DesktopResolver::load();
        assert_eq!(
            resolver.resolve("myeditor"),
            ("Example Editor".to_owned(), "editor-icon".to_owned())
        );
        assert_eq!(
            resolver.resolve("org.example.editor"),
            ("Example Editor".to_owned(), "editor-icon".to_owned())
        );
        assert_eq!(
            resolver.resolve("unknown"),
            ("unknown".to_owned(), String::new())
        );
        Ok(())
    }

    fn at(day: u32, hour: u32, minute: u32, second: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(2026, 6, day, hour, minute, second)
            .single()
            .expect("valid local timestamp")
    }

    #[test]
    fn a_summary_counts_the_week_and_month_without_locked_or_excluded_time() -> crate::Result<()> {
        let connection = test_db();
        for (date, class, seconds) in [
            ("2026-05-31", "kitty", 7),
            ("2026-06-02", "kitty", 10),
            ("2026-06-05", "kitty", 20),
            ("2026-06-08", "kitty", 3),
            ("2026-06-10", "kitty", 4),
            ("2026-06-11", "kitty", 3),
            ("2026-06-11", LOCKED_CLASS, 500),
            ("2026-06-12", "kitty", 900),
        ] {
            insert_total(&connection, date, class, seconds);
        }
        let today = at(11, 14, 0, 0).date_naive();
        let mut pending = Totals::from([((today, "firefox".to_owned()), 1)]);
        for excluded in EXCLUDED_CLASSES {
            pending.insert((today, excluded.to_owned()), 250);
        }
        let resolver = DesktopResolver {
            entries: HashMap::from([(
                "kitty".to_owned(),
                ("Kitty".to_owned(), "kitty".to_owned()),
            )]),
        };

        let summary = build_summary(
            &connection,
            &pending,
            &resolver,
            current_label(&resolver, "Quickshell"),
            &at(11, 14, 0, 0),
        )?;
        assert_eq!(summary.current, "");
        assert_eq!(current_label(&resolver, LOCKED_CLASS), "Locked");
        assert_eq!(summary.total, 4);
        assert_eq!(summary.yesterday, 4);
        assert_eq!(summary.average, 4);
        assert_eq!(summary.week_total, 11);
        assert_eq!(summary.prev_week_average, 15);
        assert_eq!(summary.week_range, "Jun 8 - Jun 14");
        assert_eq!(
            summary.week.iter().map(|day| day.total).collect::<Vec<_>>(),
            [3, 0, 4, 4, 0, 0, 0]
        );
        assert!(summary.week[3].is_target);
        let shares: Vec<_> = summary
            .apps
            .iter()
            .map(|app| (app.name.as_str(), app.percent))
            .collect();
        assert_eq!(shares, [("Kitty", 75.0), ("firefox", 25.0)]);
        assert_eq!(summary.week_apps[0].seconds, 10);
        assert_eq!(summary.month.len(), 30);
        assert_eq!(summary.month[1].as_ref().expect("Jun 2").total, 10);
        Ok(())
    }

    #[test]
    fn every_month_is_padded_to_monday_and_holds_all_its_days() -> crate::Result<()> {
        let connection = test_db();
        let resolver = DesktopResolver {
            entries: HashMap::new(),
        };
        let start = Local
            .with_ymd_and_hms(2024, 1, 15, 12, 0, 0)
            .single()
            .expect("valid local timestamp");
        for months in 0..48 {
            let now = start + chrono::Months::new(months);
            let summary =
                build_summary(&connection, &Totals::new(), &resolver, String::new(), &now)?;
            let padding = summary.month.iter().take_while(|day| day.is_none()).count();
            let first = summary.month[padding].as_ref().expect("the 1st");
            assert!(first.date.ends_with("-01"));
            assert_eq!((summary.month.len() - padding) as u32, now.num_days_in_month() as u32);
            assert_eq!(padding as u32, now.with_day(1).expect("1st").weekday().num_days_from_monday());
        }
        Ok(())
    }

    /// Whatever the clock does, no second is lost and what is on screen is
    /// what a restart would show.
    #[test]
    fn credited_time_is_conserved_across_flushes_midnights_and_clock_changes() -> crate::Result<()> {
        let mut connection = test_db();
        insert_total(&connection, "2026-06-10", "kitty", 100);
        insert_total(&connection, "2026-06-11", "kitty", 200);
        let resolver = DesktopResolver {
            entries: HashMap::new(),
        };
        let mut rng = crate::test_support::Rng(3);
        let mut tracker = Tracker::new("kitty".to_owned());
        let started = tracker.last_tick;
        let mut elapsed = StdDuration::ZERO;
        for step in 0..400 {
            elapsed += StdDuration::from_millis(rng.below(40_000) as u64);
            let now = at(9 + rng.below(5) as u32, 0, 0, 0) + Duration::seconds(rng.below(60) as i64);
            tracker.credit(&now, started + elapsed);
            tracker.locked = rng.below(4) == 0;

            let summary = |tracker: &Tracker, connection: &Connection| {
                build_summary(connection, &tracker.pending, &resolver, String::new(), &now)
                    .and_then(|summary| Ok(serde_json::to_value(summary)?))
            };
            let live = summary(&tracker, &connection)?;
            if rng.below(3) == 0 {
                tracker.flush(&mut connection)?;
                assert!(tracker.pending.is_empty());
                assert_eq!(live, summary(&tracker, &connection)?, "step {step}");
            }
        }
        tracker.flush(&mut connection)?;
        let stored: i64 =
            connection.query_row("SELECT SUM(seconds) FROM daily_totals", [], |row| row.get(0))?;
        assert_eq!(stored - 300, elapsed.as_secs() as i64);
        Ok(())
    }

    #[test]
    fn time_across_midnight_is_split_between_the_two_days() {
        let mut tracker = Tracker::new("kitty".to_owned());
        tracker.credit(&at(12, 0, 0, 3), tracker.last_tick + StdDuration::from_secs(10));
        let day = |day| (at(day, 0, 0, 0).date_naive(), "kitty".to_owned());
        assert_eq!(tracker.pending, Totals::from([(day(11), 7), (day(12), 3)]));
    }
}
