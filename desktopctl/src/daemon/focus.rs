use crate::{
    daemon::{
        SnapshotSlot, SubsystemHealth, hypr_events::HyprEvent, server::Events, session::LoginProxy,
    },
    hypr, paths,
};
use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, TimeZone};
use futures_util::StreamExt;
use rusqlite::{Connection, params};
use serde::Serialize;
use std::{
    collections::HashMap,
    fs,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    path::Path,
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
const EXCLUDED_SQL: &str = "app_class NOT IN ('__locked__', '', 'Desktop', 'Quickshell')";
const FLUSH_PERIOD: StdDuration = StdDuration::from_secs(30);
const LOCK_SETTLE: StdDuration = StdDuration::from_millis(250);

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

struct PidFd(OwnedFd);

impl PidFd {
    fn open(pid: u32) -> Option<Self> {
        let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid as libc::pid_t, 0 as libc::c_uint) };
        if fd < 0 {
            return None;
        }
        Some(Self(unsafe { OwnedFd::from_raw_fd(fd as i32) }))
    }

    fn watch(pid: u32) -> Option<(u32, AsyncFd<Self>)> {
        let fd = Self::open(pid)?;
        // PidFd owns the kernel file descriptor for the lifetime of AsyncFd.
        unsafe { AsyncFd::register(fd) }.ok().map(|afd| (pid, afd))
    }
}

impl AsRawFd for PidFd {
    fn as_raw_fd(&self) -> std::os::fd::RawFd {
        self.0.as_raw_fd()
    }
}

impl std::os::fd::AsFd for PidFd {
    fn as_fd(&self) -> std::os::fd::BorrowedFd<'_> {
        self.0.as_fd()
    }
}

async fn watch_lock_signals(
    system_bus: Option<&zbus::Connection>,
) -> Option<(
    impl futures_util::Stream<Item = LockSignal> + Unpin,
    impl futures_util::Stream<Item = bool> + Unpin,
)> {
    let connection = system_bus?;
    let login = LoginProxy::new(connection).await.ok()?;
    let sleep = login.receive_prepare_for_sleep().await.ok()?;
    let sleep_stream = sleep.filter_map(|msg| async move { msg.args().ok().map(|a| a.start) });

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
    let lock_stream = futures_util::stream::select(
        locks.map(|_| LockSignal::Lock),
        unlocks.map(|_| LockSignal::Unlock),
    );
    Some((Box::pin(lock_stream), Box::pin(sleep_stream)))
}

#[derive(Clone, Copy)]
enum LockSignal {
    Lock,
    Unlock,
}

struct Tracker {
    active_class: String,
    locked: bool,
    last_tick: Instant,
    subsec_rem: StdDuration,
    pending: HashMap<(NaiveDate, String), i64>,
    today_date: NaiveDate,
    today_totals: HashMap<String, i64>,
    month_cache: MonthCache,
    last_published_key: Option<(NaiveDate, i64, String)>,
}

impl Tracker {
    fn load(connection: &Connection, active_class: String, locked: bool) -> crate::Result<Self> {
        let now = Local::now();
        let today_date = now.date_naive();
        let today_string = today_date.format("%Y-%m-%d").to_string();
        let mut today_totals = HashMap::new();
        for (class_name, seconds) in load_raw_day_apps(connection, &today_string)? {
            today_totals.insert(class_name, seconds);
        }
        let mut month_cache = MonthCache::default();
        refresh_week_cache(connection, today_date, week_start_of(today_date), &mut month_cache)?;
        Ok(Self {
            active_class,
            locked,
            last_tick: Instant::now(),
            subsec_rem: StdDuration::ZERO,
            pending: HashMap::new(),
            today_date,
            today_totals,
            month_cache,
            last_published_key: None,
        })
    }

    fn credited(&self) -> &str {
        if self.locked {
            LOCKED_CLASS
        } else {
            &self.active_class
        }
    }

    fn credit_now(&mut self, now_local: &chrono::DateTime<Local>, now_instant: Instant) {
        let elapsed = now_instant.saturating_duration_since(self.last_tick);
        self.last_tick = now_instant;
        let credited = if self.locked {
            LOCKED_CLASS.to_owned()
        } else {
            self.active_class.clone()
        };
        let prev_date = self.today_date;
        credit_elapsed(
            &credited,
            elapsed,
            &mut self.subsec_rem,
            now_local,
            &mut self.today_date,
            &mut self.pending,
            &mut self.today_totals,
        );
        if self.today_date != prev_date {
            // Yesterday's cached apps will be refreshed on the next summary build.
            self.month_cache.week_cached_date = None;
            self.month_cache.cached_date = None;
        }
    }

    fn flush_db(&mut self, connection: &mut Connection) -> crate::Result<()> {
        flush_pending(connection, &mut self.pending)
    }

    fn publish(
        &mut self,
        connection: &Connection,
        ctx: &FocusContext,
        now_local: &chrono::DateTime<Local>,
        force: bool,
    ) -> crate::Result<()> {
        let credited = self.credited();
        if let Ok(mut shared) = ctx.attributed_class.lock()
            && *shared != credited
        {
            *shared = credited.to_owned();
        }
        let current_label = resolve_current_label(&ctx.resolver, &self.active_class, self.locked);
        let today_total: i64 = self.today_totals.values().sum();
        let publish_key = (self.today_date, today_total / 60, current_label);
        if !force && self.last_published_key.as_ref() == Some(&publish_key) {
            return Ok(());
        }
        let summary = build_summary_from_memory(
            connection,
            &ctx.resolver,
            &self.active_class,
            self.locked,
            now_local,
            &self.today_totals,
            &mut self.month_cache,
        )?;
        let payload = serde_json::to_value(&summary)?;
        ctx.focus_state.store(payload.clone());
        ctx.events.publish("focus.changed", payload);
        self.last_published_key = Some(publish_key);
        Ok(())
    }
}

/// Credits elapsed monotonic time into `pending` and `today_totals`, carrying
/// sub-second remainders across events and splitting seconds across midnight.
fn credit_elapsed(
    credited: &str,
    elapsed: StdDuration,
    subsec_rem: &mut StdDuration,
    now_local: &chrono::DateTime<Local>,
    today_date: &mut NaiveDate,
    pending: &mut HashMap<(NaiveDate, String), i64>,
    today_totals: &mut HashMap<String, i64>,
) {
    let total_elapsed = *subsec_rem + elapsed;
    let whole_secs = total_elapsed.as_secs() as i64;
    *subsec_rem = StdDuration::from_nanos(total_elapsed.subsec_nanos() as u64);

    let new_date = now_local.date_naive();
    if new_date != *today_date {
        today_totals.clear();
        *today_date = new_date;
    }

    if whole_secs <= 0 || credited.is_empty() {
        return;
    }

    let midnight_naive = NaiveDateTime::new(new_date, chrono::NaiveTime::MIN);
    let secs_since_midnight = Local
        .from_local_datetime(&midnight_naive)
        .earliest()
        .map(|midnight| (now_local.timestamp() - midnight.timestamp()).max(0))
        .unwrap_or(whole_secs);

    let today_secs = whole_secs.min(secs_since_midnight);
    let prior_secs = whole_secs - today_secs;

    if prior_secs > 0
        && let Some(yesterday) = new_date.pred_opt()
    {
        *pending
            .entry((yesterday, credited.to_owned()))
            .or_insert(0) += prior_secs;
    }
    if today_secs > 0 {
        *pending
            .entry((new_date, credited.to_owned()))
            .or_insert(0) += today_secs;
        if is_counted_class(credited) {
            *today_totals.entry(credited.to_owned()).or_insert(0) += today_secs;
        }
    }
}

fn is_counted_class(class_name: &str) -> bool {
    class_name != LOCKED_CLASS && !EXCLUDED_CLASSES.contains(&class_name)
}

fn flush_pending(
    connection: &mut Connection,
    pending: &mut HashMap<(NaiveDate, String), i64>,
) -> crate::Result<()> {
    if pending.is_empty() {
        return Ok(());
    }
    let tx = connection.transaction()?;
    {
        let mut stmt = tx.prepare_cached(
            "INSERT INTO daily_totals (date, app_class, seconds) VALUES (?1, ?2, ?3)
             ON CONFLICT(date, app_class) DO UPDATE SET seconds = seconds + excluded.seconds",
        )?;
        for ((date, app_class), seconds) in pending.iter() {
            if *seconds > 0 {
                let date_str = date.format("%Y-%m-%d").to_string();
                stmt.execute(params![date_str, app_class, seconds])?;
            }
        }
    }
    tx.commit()?;
    pending.clear();
    Ok(())
}

pub struct FocusContext {
    pub attributed_class: Arc<Mutex<String>>,
    pub focus_state: SnapshotSlot,
    pub resolver: Arc<DesktopResolver>,
    pub events: Events,
    pub system_bus: Option<zbus::Connection>,
}

/// `attributed_class` receives the class each second is credited to.
pub async fn run(
    mut hypr_rx: broadcast::Receiver<HyprEvent>,
    ctx: FocusContext,
    mut shutdown: watch::Receiver<bool>,
    health: SubsystemHealth,
) -> crate::Result<()> {
    let mut connection = init_db()?;
    let active_class = tokio::task::spawn_blocking(get_active_class)
        .await
        .unwrap_or_default();
    let initial_lock_pid = tokio::task::spawn_blocking(|| crate::proc_util::find_first_pid("hyprlock"))
        .await
        .ok()
        .flatten();

    let mut tracker = tokio::task::block_in_place(|| {
        Tracker::load(&connection, active_class, initial_lock_pid.is_some())
    })?;
    let mut lock_pidfd = initial_lock_pid.and_then(PidFd::watch);
    let mut lock_fallback_pid = initial_lock_pid.filter(|_| lock_pidfd.is_none());

    tokio::task::block_in_place(|| tracker.publish(&connection, &ctx, &Local::now(), true))?;

    let signals = watch_lock_signals(ctx.system_bus.as_ref()).await;
    let (mut lock_stream, mut sleep_stream) = match signals {
        Some((l, s)) => (Some(l), Some(s)),
        None => (None, None),
    };

    let mut flush_ticks = tokio::time::interval(FLUSH_PERIOD);
    flush_ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut lock_settle: Option<std::pin::Pin<Box<tokio::time::Sleep>>> = None;
    health.set_running("focus tracker");

    loop {
        let mut error_msg: Option<String> = None;

        tokio::select! {
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    let now_local = Local::now();
                    let now_inst = Instant::now();
                    tokio::task::block_in_place(|| {
                        tracker.credit_now(&now_local, now_inst);
                        let _ = tracker.flush_db(&mut connection);
                    });
                    return Ok(());
                }
            }
            event = hypr_rx.recv() => match event {
                Ok(HyprEvent::Connected) | Err(broadcast::error::RecvError::Lagged(_)) => {
                    let new_class = tokio::task::spawn_blocking(get_active_class)
                        .await
                        .unwrap_or_default();
                    let now_local = Local::now();
                    let now_inst = Instant::now();
                    if let Err(err) = tokio::task::block_in_place(|| -> crate::Result<()> {
                        tracker.credit_now(&now_local, now_inst);
                        tracker.active_class = new_class;
                        tracker.publish(&connection, &ctx, &now_local, false)
                    }) {
                        error_msg = Some(err.to_string());
                    }
                }
                Ok(HyprEvent::Line(line)) => {
                    if let Some(rest) = line.strip_prefix("activewindow>>") {
                        let class_name = rest
                            .split_once(',')
                            .map(|(class_name, _)| class_name)
                            .unwrap_or(rest);
                        if class_name != tracker.active_class {
                            let now_local = Local::now();
                            let now_inst = Instant::now();
                            let new_class = class_name.to_owned();
                            if let Err(err) = tokio::task::block_in_place(|| -> crate::Result<()> {
                                tracker.credit_now(&now_local, now_inst);
                                tracker.active_class = new_class;
                                tracker.publish(&connection, &ctx, &now_local, false)
                            }) {
                                error_msg = Some(err.to_string());
                            }
                        }
                    }
                }
                Err(broadcast::error::RecvError::Closed) => {
                    let now_local = Local::now();
                    let now_inst = Instant::now();
                    tokio::task::block_in_place(|| {
                        tracker.credit_now(&now_local, now_inst);
                        let _ = tracker.flush_db(&mut connection);
                    });
                    return Ok(());
                }
            },
            sig = async {
                match lock_stream.as_mut() {
                    Some(s) => s.next().await,
                    None => std::future::pending().await,
                }
            } => {
                match sig {
                    Some(LockSignal::Lock) => {
                        let now_local = Local::now();
                        let now_inst = Instant::now();
                        if let Err(err) = tokio::task::block_in_place(|| -> crate::Result<()> {
                            tracker.credit_now(&now_local, now_inst);
                            tracker.locked = true;
                            tracker.publish(&connection, &ctx, &now_local, true)
                        }) {
                            error_msg = Some(err.to_string());
                        }
                        lock_settle = Some(Box::pin(tokio::time::sleep(LOCK_SETTLE)));
                    }
                    Some(LockSignal::Unlock) => {
                        lock_settle = None;
                        lock_pidfd = None;
                        lock_fallback_pid = None;
                        let now_local = Local::now();
                        let now_inst = Instant::now();
                        if let Err(err) = tokio::task::block_in_place(|| -> crate::Result<()> {
                            tracker.credit_now(&now_local, now_inst);
                            tracker.locked = false;
                            tracker.publish(&connection, &ctx, &now_local, true)
                        }) {
                            error_msg = Some(err.to_string());
                        }
                    }
                    None => lock_stream = None,
                }
            }
            sleep = async {
                match sleep_stream.as_mut() {
                    Some(s) => s.next().await,
                    None => std::future::pending().await,
                }
            } => {
                match sleep {
                    Some(true) => {
                        let now_local = Local::now();
                        let now_inst = Instant::now();
                        if let Err(err) = tokio::task::block_in_place(|| -> crate::Result<()> {
                            tracker.credit_now(&now_local, now_inst);
                            tracker.flush_db(&mut connection)
                        }) {
                            error_msg = Some(err.to_string());
                        }
                    }
                    Some(false) => {
                        // Exclude suspend interval; monotonic Instant does not advance during S3/S0ix
                        // or resets cleanly here after waking.
                        tracker.last_tick = Instant::now();
                        tracker.subsec_rem = StdDuration::ZERO;
                    }
                    None => sleep_stream = None,
                }
            }
            () = async {
                match lock_settle.as_mut() {
                    Some(sleep) => sleep.await,
                    None => std::future::pending().await,
                }
            } => {
                lock_settle = None;
                if let Some(pid) = tokio::task::spawn_blocking(|| crate::proc_util::find_first_pid("hyprlock"))
                    .await
                    .ok()
                    .flatten()
                {
                    if let Some(pair) = PidFd::watch(pid) {
                        lock_pidfd = Some(pair);
                        lock_fallback_pid = None;
                    } else {
                        lock_fallback_pid = Some(pid);
                    }
                }
            }
            ready = async {
                match lock_pidfd.as_ref() {
                    Some((_, afd)) => afd.readable().await.map(|_| ()),
                    None => std::future::pending().await,
                }
            } => {
                let _ = ready;
                lock_pidfd = None;
                lock_fallback_pid = None;
                let now_local = Local::now();
                let now_inst = Instant::now();
                if let Err(err) = tokio::task::block_in_place(|| -> crate::Result<()> {
                    tracker.credit_now(&now_local, now_inst);
                    tracker.locked = false;
                    tracker.publish(&connection, &ctx, &now_local, true)
                }) {
                    error_msg = Some(err.to_string());
                }
            }
            _ = flush_ticks.tick() => {
                let lock_pid = if lock_pidfd.is_some() {
                    None
                } else if let Some(pid) = lock_fallback_pid {
                    if Path::new(&format!("/proc/{pid}")).exists() {
                        Some(pid)
                    } else {
                        lock_fallback_pid = None;
                        None
                    }
                } else {
                    tokio::task::spawn_blocking(|| crate::proc_util::find_first_pid("hyprlock"))
                        .await
                        .ok()
                        .flatten()
                };
                if lock_pidfd.is_none()
                    && let Some(pid) = lock_pid
                {
                    if let Some(pair) = PidFd::watch(pid) {
                        lock_pidfd = Some(pair);
                    } else {
                        lock_fallback_pid = Some(pid);
                    }
                }
                let is_locked = lock_pidfd.is_some() || lock_pid.is_some();
                let now_local = Local::now();
                let now_inst = Instant::now();
                if let Err(err) = tokio::task::block_in_place(|| -> crate::Result<()> {
                    tracker.credit_now(&now_local, now_inst);
                    let lock_changed = tracker.locked != is_locked;
                    tracker.locked = is_locked;
                    tracker.flush_db(&mut connection)?;
                    tracker.publish(&connection, &ctx, &now_local, lock_changed)
                }) {
                    error_msg = Some(err.to_string());
                }
            }
        }

        match error_msg {
            None => health.set_running("focus tracker"),
            Some(error) => {
                tracing::warn!(error = %error, "focus tracker tick failed");
                health.set_degraded("focus tracker", error);
            }
        }
    }
}

#[derive(Default)]
struct MonthCache {
    cached_date: Option<NaiveDate>,
    past_sums: HashMap<String, i64>,
    week_cached_date: Option<NaiveDate>,
    past_week_day_apps: HashMap<String, Vec<(String, i64)>>,
    prev_week_average: i64,
}

fn week_start_of(today: NaiveDate) -> NaiveDate {
    let weekday = i64::from(today.weekday().num_days_from_monday());
    today - Duration::days(weekday)
}

fn resolve_current_label(resolver: &DesktopResolver, current_class: &str, locked: bool) -> String {
    if locked {
        "Locked".to_owned()
    } else if current_class.is_empty() || EXCLUDED_CLASSES.contains(&current_class) {
        String::new()
    } else {
        resolver.resolve(current_class).0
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

#[cfg(test)]
fn build_summary(
    connection: &Connection,
    resolver: &DesktopResolver,
    current_class: &str,
    locked: bool,
    now: &chrono::DateTime<Local>,
    month_cache: &mut MonthCache,
) -> crate::Result<Summary> {
    let today_string = now.date_naive().format("%Y-%m-%d").to_string();
    let today_totals: HashMap<String, i64> = load_raw_day_apps(connection, &today_string)?
        .into_iter()
        .collect();
    build_summary_from_memory(
        connection,
        resolver,
        current_class,
        locked,
        now,
        &today_totals,
        month_cache,
    )
}

fn build_summary_from_memory(
    connection: &Connection,
    resolver: &DesktopResolver,
    current_class: &str,
    locked: bool,
    now: &chrono::DateTime<Local>,
    today_totals: &HashMap<String, i64>,
    month_cache: &mut MonthCache,
) -> crate::Result<Summary> {
    let today = now.date_naive();
    let week_start = week_start_of(today);
    let week_end = week_start + Duration::days(6);
    let yesterday = today - Duration::days(1);
    let yesterday_string = yesterday.format("%Y-%m-%d").to_string();

    refresh_week_cache(connection, today, week_start, month_cache)?;

    let total: i64 = today_totals
        .iter()
        .filter(|(class_name, _)| is_counted_class(class_name))
        .map(|(_, &seconds)| seconds)
        .sum();

    let day_sum = |date: NaiveDate, date_str: &str| -> i64 {
        if date == today {
            total
        } else {
            month_cache
                .past_week_day_apps
                .get(date_str)
                .map(|apps| apps.iter().map(|(_, s)| *s).sum())
                .unwrap_or(0)
        }
    };

    let yesterday_total = if yesterday >= week_start && yesterday < today {
        day_sum(yesterday, &yesterday_string)
    } else {
        load_daily_sums(connection, yesterday, yesterday)?
            .get(&yesterday_string)
            .copied()
            .unwrap_or(0)
    };

    let mut week = Vec::with_capacity(7);
    let mut nonzero_week_totals = Vec::new();
    let mut week_total: i64 = 0;

    let mut today_raw_apps: Vec<(String, i64)> = today_totals
        .iter()
        .filter(|(class_name, seconds)| **seconds > 0 && is_counted_class(class_name))
        .map(|(class_name, seconds)| (class_name.clone(), *seconds))
        .collect();
    today_raw_apps.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let apps = build_app_entries(&today_raw_apps, resolver, total, None);
    let mut week_app_totals: HashMap<String, i64> = HashMap::new();

    for offset in 0..7 {
        let date = week_start + Duration::days(offset);
        let date_string = date.format("%Y-%m-%d").to_string();
        let day_total = day_sum(date, &date_string);
        week_total += day_total;

        let raw_apps = if date == today {
            today_raw_apps.as_slice()
        } else {
            month_cache
                .past_week_day_apps
                .get(&date_string)
                .map(Vec::as_slice)
                .unwrap_or(&[])
        };
        for (class_name, seconds) in raw_apps {
            *week_app_totals.entry(class_name.clone()).or_insert(0) += seconds;
        }
        let day_apps = build_app_entries(raw_apps, resolver, day_total, Some(12));

        week.push(WeekEntry {
            date: date_string,
            day: date.format("%a").to_string(),
            total: day_total,
            is_target: date == today,
            apps: day_apps,
        });
        if day_total > 0 {
            nonzero_week_totals.push(day_total);
        }
    }

    let average = average_nonzero(&nonzero_week_totals);
    let week_range = format!(
        "{} - {}",
        week_start.format("%b %-d"),
        week_end.format("%b %-d")
    );

    let week_raw_apps: Vec<(String, i64)> = week_app_totals.into_iter().collect();
    let week_apps = build_app_entries(&week_raw_apps, resolver, week_total, Some(15));

    let current = resolve_current_label(resolver, current_class, locked);

    let month = load_month(connection, today, total, month_cache)?;

    Ok(Summary {
        last_updated: now.timestamp(),
        total,
        average,
        week_total,
        prev_week_average: month_cache.prev_week_average,
        week_range,
        yesterday: yesterday_total,
        current,
        apps,
        week_apps,
        week,
        month,
    })
}

fn load_daily_sums(
    connection: &Connection,
    range_start: NaiveDate,
    range_end: NaiveDate,
) -> crate::Result<HashMap<String, i64>> {
    let mut statement = connection.prepare(&format!(
        "SELECT date, SUM(seconds)
         FROM daily_totals
         WHERE date BETWEEN ? AND ? AND {EXCLUDED_SQL}
         GROUP BY date",
    ))?;
    let (range_start, range_end) = (
        range_start.format("%Y-%m-%d").to_string(),
        range_end.format("%Y-%m-%d").to_string(),
    );
    let rows = statement.query_map(params![range_start, range_end], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
    })?;

    let mut sums = HashMap::new();
    for row in rows {
        let (date, total) = row?;
        sums.insert(date, total);
    }

    Ok(sums)
}

fn average_nonzero(totals: &[i64]) -> i64 {
    if totals.is_empty() {
        0
    } else {
        round_half_even(totals.iter().sum::<i64>(), totals.len() as i64)
    }
}

fn refresh_week_cache(
    connection: &Connection,
    today: NaiveDate,
    week_start: NaiveDate,
    cache: &mut MonthCache,
) -> crate::Result<()> {
    if cache.week_cached_date == Some(today) {
        return Ok(());
    }

    let prev_week_start = week_start - Duration::days(7);
    let prev_week_end = week_start - Duration::days(1);
    let prev_sums = load_daily_sums(connection, prev_week_start, prev_week_end)?;
    let prev_nonzero: Vec<i64> = prev_sums.values().copied().filter(|&v| v > 0).collect();
    cache.prev_week_average = average_nonzero(&prev_nonzero);

    let mut past_week_day_apps: HashMap<String, Vec<(String, i64)>> = HashMap::new();
    if week_start < today {
        let mut statement = connection.prepare(&format!(
            "SELECT date, app_class, SUM(seconds)
             FROM daily_totals
             WHERE date >= ? AND date < ? AND {EXCLUDED_SQL}
             GROUP BY date, app_class",
        ))?;
        let start_str = week_start.format("%Y-%m-%d").to_string();
        let today_str = today.format("%Y-%m-%d").to_string();
        let rows = statement.query_map(params![start_str, today_str], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        for row in rows {
            let (date, class_name, seconds) = row?;
            past_week_day_apps
                .entry(date)
                .or_default()
                .push((class_name, seconds));
        }
    }

    cache.past_week_day_apps = past_week_day_apps;
    cache.week_cached_date = Some(today);
    Ok(())
}

fn load_raw_day_apps(connection: &Connection, day: &str) -> crate::Result<Vec<(String, i64)>> {
    let mut statement = connection.prepare(&format!(
        "SELECT app_class, SUM(seconds)
         FROM daily_totals
         WHERE date = ? AND {EXCLUDED_SQL}
         GROUP BY app_class
         ORDER BY SUM(seconds) DESC",
    ))?;
    let rows = statement.query_map(params![day], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
    })?;

    let mut raw = Vec::new();
    for row in rows {
        raw.push(row?);
    }
    Ok(raw)
}

fn build_app_entries(
    raw: &[(String, i64)],
    resolver: &DesktopResolver,
    total: i64,
    limit: Option<usize>,
) -> Vec<AppEntry> {
    let mut sorted = raw
        .iter()
        .filter(|(class_name, seconds)| *seconds > 0 && !EXCLUDED_CLASSES.contains(&class_name.as_str()))
        .cloned()
        .collect::<Vec<_>>();
    sorted.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    if let Some(max) = limit {
        sorted.truncate(max);
    }

    sorted
        .into_iter()
        .map(|(class_name, seconds)| {
            let (name, icon) = resolver.resolve(&class_name);
            AppEntry {
                class_name,
                name,
                icon,
                seconds,
                percent: if total > 0 {
                    round_half_even(seconds * 1000, total) as f64 / 10.0
                } else {
                    0.0
                },
            }
        })
        .collect()
}

fn load_month(
    connection: &Connection,
    today: NaiveDate,
    today_total: i64,
    cache: &mut MonthCache,
) -> crate::Result<Vec<Option<MonthEntry>>> {
    let today_string = today.format("%Y-%m-%d").to_string();
    if cache.cached_date != Some(today) {
        let month_prefix = today.format("%Y-%m-").to_string();
        let mut statement = connection.prepare(&format!(
            "SELECT date, SUM(seconds)
             FROM daily_totals
             WHERE date LIKE ? AND date < ? AND {EXCLUDED_SQL}
             GROUP BY date",
        ))?;
        let month_pattern = format!("{month_prefix}%");
        let rows = statement.query_map(params![month_pattern, today_string], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?;

        let mut past_sums = HashMap::new();
        for row in rows {
            let (date, total) = row?;
            past_sums.insert(date, total);
        }
        cache.past_sums = past_sums;
        cache.cached_date = Some(today);
    }

    let first_day = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).expect("valid month");
    let first_weekday = first_day.weekday().num_days_from_monday() as usize;
    let next_month = if today.month() == 12 {
        NaiveDate::from_ymd_opt(today.year() + 1, 1, 1).expect("valid next year")
    } else {
        NaiveDate::from_ymd_opt(today.year(), today.month() + 1, 1).expect("valid next month")
    };
    let days_in_month = (next_month - first_day).num_days() as u32;

    let mut month = vec![None; first_weekday];
    for day in 1..=days_in_month {
        let date = NaiveDate::from_ymd_opt(today.year(), today.month(), day).expect("valid day");
        let date_string = date.format("%Y-%m-%d").to_string();
        let total = if date == today {
            today_total
        } else {
            *cache.past_sums.get(&date_string).unwrap_or(&0)
        };
        month.push(Some(MonthEntry {
            date: date_string,
            total,
            is_target: date == today,
        }));
    }

    Ok(month)
}

fn get_active_class() -> String {
    hypr::active_window()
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

    #[test]
    fn build_summary_excludes_locked_and_excluded_classes_and_computes_week_and_apps()
    -> crate::Result<()> {
        let connection = test_db();
        // Previous week (Monday 2026-06-01 .. Sunday 2026-06-07)
        insert_total(&connection, "2026-06-02", "kitty", 10);
        insert_total(&connection, "2026-06-05", "kitty", 20);
        // Monday 2026-06-08 through Thursday 2026-06-11
        insert_total(&connection, "2026-06-08", "kitty", 3);
        insert_total(&connection, "2026-06-10", "kitty", 4);
        insert_total(&connection, "2026-06-11", "kitty", 3);
        insert_total(&connection, "2026-06-11", "firefox", 1);
        insert_total(&connection, "2026-06-11", LOCKED_CLASS, 500);
        for excluded in EXCLUDED_CLASSES {
            insert_total(&connection, "2026-06-11", excluded, 250);
        }

        let resolver = DesktopResolver {
            entries: HashMap::from([(
                "kitty".to_owned(),
                ("Kitty".to_owned(), "kitty".to_owned()),
            )]),
        };
        let now = Local
            .with_ymd_and_hms(2026, 6, 11, 14, 0, 0)
            .single()
            .expect("valid local timestamp");
        let mut cache = MonthCache::default();

        let summary = build_summary(
            &connection,
            &resolver,
            "Quickshell",
            false,
            &now,
            &mut cache,
        )?;
        assert_eq!(summary.total, 4);
        assert_eq!(summary.yesterday, 4);
        assert_eq!(summary.average, 4);
        assert_eq!(summary.week_total, 11);
        assert_eq!(summary.prev_week_average, 15);
        assert_eq!(summary.week_range, "Jun 8 - Jun 14");
        assert_eq!(summary.week.len(), 7);
        assert!(summary.week[3].is_target);
        assert_eq!(summary.week[0].apps.len(), 1);
        assert_eq!(summary.week[0].apps[0].name, "Kitty");
        assert_eq!(summary.week[0].apps[0].seconds, 3);
        assert_eq!(summary.current, "");
        assert_eq!(summary.apps.len(), 2);
        assert_eq!(summary.apps[0].name, "Kitty");
        assert_eq!(summary.apps[0].percent, 75.0);
        assert_eq!(summary.apps[1].name, "firefox");
        assert_eq!(summary.apps[1].percent, 25.0);

        let expected_sql = format!(
            "app_class NOT IN ('{LOCKED_CLASS}', '{}')",
            EXCLUDED_CLASSES.join("', '")
        );
        assert_eq!(EXCLUDED_SQL, expected_sql);
        assert_eq!(summary.week_apps.len(), 2);
        assert_eq!(summary.week_apps[0].name, "Kitty");
        assert_eq!(summary.week_apps[0].seconds, 10);

        let locked_summary =
            build_summary(&connection, &resolver, "kitty", true, &now, &mut cache)?;
        assert_eq!(locked_summary.current, "Locked");
        Ok(())
    }

    #[test]
    fn load_month_pads_monday_offset_handles_december_rollover_and_caches_past_days()
    -> crate::Result<()> {
        let connection = test_db();
        insert_total(&connection, "2026-12-01", "kitty", 120);
        insert_total(&connection, "2026-12-15", "kitty", 60);

        let dec15 = NaiveDate::from_ymd_opt(2026, 12, 15).expect("valid date");
        let mut cache = MonthCache::default();
        let first = load_month(&connection, dec15, 300, &mut cache)?;

        // 2026-12-01 is Tuesday -> 1 leading padding slot + 31 December days.
        assert_eq!(first.len(), 32);
        assert!(first[0].is_none());
        let day1 = first[1].as_ref().expect("Dec 1 entry");
        assert_eq!(day1.date, "2026-12-01");
        assert_eq!(day1.total, 120);
        assert!(!day1.is_target);
        let target = first[15].as_ref().expect("Dec 15 entry");
        assert_eq!(target.total, 300);
        assert!(target.is_target);

        // Mutating a past day on the same date reads from MonthCache rather than re-querying.
        insert_total(&connection, "2026-12-02", "kitty", 999);
        let cached = load_month(&connection, dec15, 450, &mut cache)?;
        assert_eq!(cached[2].as_ref().expect("Dec 2 entry").total, 0);
        assert_eq!(cached[15].as_ref().expect("Dec 15 entry").total, 450);

        let dec16 = NaiveDate::from_ymd_opt(2026, 12, 16).expect("valid date");
        let refreshed = load_month(&connection, dec16, 10, &mut cache)?;
        assert_eq!(refreshed[2].as_ref().expect("Dec 2 entry").total, 999);
        Ok(())
    }

    #[test]
    fn credit_elapsed_carries_subsec_remainder_splits_midnight_and_flushes() -> crate::Result<()> {
        let mut conn = test_db();
        let day1 = NaiveDate::from_ymd_opt(2026, 6, 11).expect("valid date");
        let day2 = NaiveDate::from_ymd_opt(2026, 6, 12).expect("valid date");
        let mut subsec = StdDuration::ZERO;
        let mut today_date = day1;
        let mut pending = HashMap::new();
        let mut today_totals = HashMap::new();

        // Two sub-second ticks sum across 1 second.
        let t1 = Local
            .with_ymd_and_hms(2026, 6, 11, 23, 59, 50)
            .single()
            .expect("valid ts");
        credit_elapsed(
            "kitty",
            StdDuration::from_millis(600),
            &mut subsec,
            &t1,
            &mut today_date,
            &mut pending,
            &mut today_totals,
        );
        assert!(pending.is_empty());
        credit_elapsed(
            "kitty",
            StdDuration::from_millis(600),
            &mut subsec,
            &t1,
            &mut today_date,
            &mut pending,
            &mut today_totals,
        );
        assert_eq!(pending.get(&(day1, "kitty".to_owned())), Some(&1));
        assert_eq!(today_totals.get("kitty"), Some(&1));
        assert_eq!(subsec, StdDuration::from_millis(200));

        // 10 seconds elapsed ending 3 seconds past midnight -> 7s on day1, 3s on day2.
        let t2 = Local
            .with_ymd_and_hms(2026, 6, 12, 0, 0, 3)
            .single()
            .expect("valid ts");
        credit_elapsed(
            "kitty",
            StdDuration::from_secs(10),
            &mut subsec,
            &t2,
            &mut today_date,
            &mut pending,
            &mut today_totals,
        );
        assert_eq!(today_date, day2);
        assert_eq!(pending.get(&(day1, "kitty".to_owned())), Some(&8));
        assert_eq!(pending.get(&(day2, "kitty".to_owned())), Some(&3));
        assert_eq!(today_totals.get("kitty"), Some(&3));

        // Locked time is persisted to pending/SQLite, but excluded from counted today_totals.
        let t3 = Local
            .with_ymd_and_hms(2026, 6, 12, 0, 0, 10)
            .single()
            .expect("valid ts");
        credit_elapsed(
            LOCKED_CLASS,
            StdDuration::from_secs(5),
            &mut subsec,
            &t3,
            &mut today_date,
            &mut pending,
            &mut today_totals,
        );
        assert_eq!(pending.get(&(day2, LOCKED_CLASS.to_owned())), Some(&5));
        assert!(!today_totals.contains_key(LOCKED_CLASS));

        flush_pending(&mut conn, &mut pending)?;
        assert!(pending.is_empty());
        let day1_apps = load_raw_day_apps(&conn, "2026-06-11")?;
        let day2_apps = load_raw_day_apps(&conn, "2026-06-12")?;
        assert_eq!(day1_apps, vec![("kitty".to_owned(), 8)]);
        assert_eq!(day2_apps, vec![("kitty".to_owned(), 3)]);
        Ok(())
    }
}
