use crate::paths;
use chrono::{
    DateTime, Datelike, Days, Duration, Local, LocalResult, NaiveDate, TimeZone, Timelike, Utc,
};
use serde::{Deserialize, Serialize};
use std::{
    env, io,
    path::PathBuf,
    process::Command,
    time::{Duration as StdDuration, SystemTime, UNIX_EPOCH},
};

pub const DEFAULT_LATITUDE: f64 = 30.6280;
pub const DEFAULT_LONGITUDE: f64 = -96.3344;
/// `"<latitude>,<longitude>"` for a host that declares where it is instead of
/// asking GeoClue. A stationary machine gains nothing from geolocation and
/// loses correctness when GeoClue guesses wrong, so the pin outranks every
/// other source — a stale cache from somewhere else must not shadow it.
const LOCATION_PIN_ENV: &str = "DESKTOPCTL_LOCATION";
pub const HYPRSUNSET_TEMP: i32 = 4500;
pub const DARK_ON_HOUR: u32 = 23;
pub const DARK_OFF_HOUR: u32 = 6;
const LOCATION_CACHE_MAX_AGE: StdDuration = StdDuration::from_secs(6 * 60 * 60);
/// Coordinates this close (~0.1 m) are the same fix; anything further apart
/// is a different one and cannot borrow the other's name.
const COORDINATE_EPSILON: f64 = 1e-6;

#[derive(Debug, Clone, Copy)]
pub struct Coordinates {
    pub latitude: f64,
    pub longitude: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DaySun {
    Normal {
        sunrise: DateTime<Utc>,
        sunset: DateTime<Utc>,
    },
    PolarDay,
    PolarNight,
}

#[derive(Debug, Clone)]
pub struct SolarStatus {
    pub location: Coordinates,
    pub sunrise: Option<DateTime<Local>>,
    pub sunset: Option<DateTime<Local>>,
    pub is_night: bool,
    pub is_dark: bool,
    pub next_sunrise: Option<DateTime<Local>>,
    pub next_sunset: Option<DateTime<Local>>,
    pub next_dark_on: DateTime<Local>,
    pub next_dark_off: DateTime<Local>,
}

struct LocationResolution {
    coordinates: Coordinates,
    source: &'static str,
    cache_age_secs: Option<u64>,
}

#[derive(Debug, Deserialize, Serialize)]
struct CachedLocation {
    latitude: f64,
    longitude: f64,
    /// Unix seconds when GeoClue produced this fix; absent means stale.
    #[serde(default)]
    fixed_at: Option<u64>,
    // Describes these coordinates only; dropped whenever they are refreshed.
    #[serde(default)]
    place: Option<String>,
}

impl CachedLocation {
    fn coordinates(&self) -> Option<Coordinates> {
        validated_coordinates(self.latitude, self.longitude)
    }

    fn is_fresh(&self, now: u64) -> bool {
        self.fixed_at
            .and_then(|fixed_at| now.checked_sub(fixed_at))
            .is_some_and(|age| age <= LOCATION_CACHE_MAX_AGE.as_secs())
    }

    fn describes(&self, location: Coordinates) -> bool {
        (self.latitude - location.latitude).abs() < COORDINATE_EPSILON
            && (self.longitude - location.longitude).abs() < COORDINATE_EPSILON
    }

    /// `location` plus its name, keeping the fix time only when `previous`
    /// is the same fix: a name changes nothing about how old the fix is.
    fn named(previous: Option<&Self>, location: Coordinates, place: String) -> Self {
        Self {
            latitude: location.latitude,
            longitude: location.longitude,
            fixed_at: previous
                .filter(|previous| previous.describes(location))
                .and_then(|previous| previous.fixed_at),
            place: Some(place),
        }
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

pub fn print_status(json_output: bool) -> crate::Result<()> {
    let resolved = resolve_location_with_source()?;
    let status = status_for_now(Local::now(), resolved.coordinates);
    let place = resolve_place_name(resolved.coordinates);

    if json_output {
        let payload = serde_json::json!({
            "place": place,
            "location": {
                "latitude": status.location.latitude,
                "longitude": status.location.longitude,
            },
            "source": resolved.source,
            "cache_age_secs": resolved.cache_age_secs,
            "sunrise": status.sunrise.map(|when| when.to_rfc3339()),
            "sunset": status.sunset.map(|when| when.to_rfc3339()),
            "is_night": status.is_night,
            "is_dark": status.is_dark,
            "next_sunrise": status.next_sunrise.map(|when| when.to_rfc3339()),
            "next_sunset": status.next_sunset.map(|when| when.to_rfc3339()),
            "next_dark_on": status.next_dark_on.to_rfc3339(),
            "next_dark_off": status.next_dark_off.to_rfc3339(),
        });
        println!("{}", serde_json::to_string(&payload)?);
        return Ok(());
    }

    let format_time = |when: Option<DateTime<Local>>, fmt: &str| {
        when.map_or_else(|| "--:--".to_owned(), |dt| dt.format(fmt).to_string())
    };
    if let Some(place) = place {
        println!("Place:    {place}");
    }
    println!(
        "Location: {:.4}, {:.4} ({})",
        status.location.latitude, status.location.longitude, resolved.source
    );
    println!(
        "Sunrise:  {}  Sunset: {}",
        format_time(status.sunrise, "%H:%M"),
        format_time(status.sunset, "%H:%M"),
    );
    println!(
        "State:    night={}  dark_hint={}",
        status.is_night, status.is_dark
    );
    println!(
        "Next:     sunrise={}  sunset={}  dark_on={}  dark_off={}",
        format_time(status.next_sunrise, "%m-%d %H:%M"),
        format_time(status.next_sunset, "%m-%d %H:%M"),
        status.next_dark_on.format("%m-%d %H:%M"),
        status.next_dark_off.format("%m-%d %H:%M")
    );

    Ok(())
}

fn location_cache_path() -> io::Result<PathBuf> {
    Ok(paths::xdg_cache_home()?.join("desktopctl/location.json"))
}

pub fn resolve_location() -> io::Result<Coordinates> {
    resolve_location_with_source().map(|resolved| resolved.coordinates)
}

fn resolve_location_with_source() -> io::Result<LocationResolution> {
    if let Some(coordinates) = pinned_location() {
        return Ok(LocationResolution {
            coordinates,
            source: "pin",
            cache_age_secs: None,
        });
    }

    let cache_path = location_cache_path()?;
    let now = unix_now();
    let cached = read_cached_location(&cache_path);
    let cached_location = cached.as_ref().and_then(CachedLocation::coordinates);
    let cache_age_secs = cached
        .as_ref()
        .and_then(|entry| entry.fixed_at)
        .and_then(|fixed_at| now.checked_sub(fixed_at));

    if let Some(coordinates) = cached_location
        && cached.as_ref().is_some_and(|entry| entry.is_fresh(now))
    {
        return Ok(LocationResolution {
            coordinates,
            source: "cache",
            cache_age_secs,
        });
    }

    if let Some(coordinates) = query_geoclue() {
        let payload = CachedLocation {
            latitude: coordinates.latitude,
            longitude: coordinates.longitude,
            fixed_at: Some(now),
            place: None,
        };
        if let Err(error) = write_cached_location(&cache_path, &payload) {
            eprintln!(
                "warning: failed to cache GeoClue location at {}: {error}",
                cache_path.display()
            );
        }

        return Ok(LocationResolution {
            coordinates,
            source: "geoclue",
            cache_age_secs: Some(0),
        });
    }

    if let Some(coordinates) = cached_location {
        return Ok(LocationResolution {
            coordinates,
            source: "stale_cache",
            cache_age_secs,
        });
    }

    Ok(LocationResolution {
        coordinates: Coordinates {
            latitude: DEFAULT_LATITUDE,
            longitude: DEFAULT_LONGITUDE,
        },
        source: "fallback",
        cache_age_secs: None,
    })
}

pub fn status_for_now(now: DateTime<Local>, location: Coordinates) -> SolarStatus {
    let today = now.date_naive();
    let yesterday = today
        .checked_sub_days(Days::new(1))
        .expect("valid yesterday");
    let tomorrow = today
        .checked_add_days(Days::new(1))
        .expect("valid tomorrow");

    let sun_yesterday = sun_times(location.latitude, location.longitude, yesterday);
    let sun_today = sun_times(location.latitude, location.longitude, today);
    let sun_tomorrow = sun_times(location.latitude, location.longitude, tomorrow);

    let local_window = |sun: DaySun| match sun {
        DaySun::Normal { sunrise, sunset } => {
            Some((sunrise.with_timezone(&Local), sunset.with_timezone(&Local)))
        }
        DaySun::PolarDay | DaySun::PolarNight => None,
    };

    let windows = [
        local_window(sun_yesterday),
        local_window(sun_today),
        local_window(sun_tomorrow),
    ];
    let (sunrise, sunset) = windows[1]
        .map(|(sr, ss)| (Some(sr), Some(ss)))
        .unwrap_or((None, None));

    let in_daylight_window = windows
        .iter()
        .flatten()
        .any(|(sr, ss)| now >= *sr && now < *ss);
    let is_night = match sun_today {
        DaySun::PolarDay => false,
        DaySun::PolarNight | DaySun::Normal { .. } => !in_daylight_window,
    };

    let next_sunrise = windows
        .iter()
        .flatten()
        .map(|(sr, _)| *sr)
        .filter(|sr| *sr > now)
        .min();
    let next_sunset = windows
        .iter()
        .flatten()
        .map(|(_, ss)| *ss)
        .filter(|ss| *ss > now)
        .min();

    let dark_on_today = local_datetime(today, DARK_ON_HOUR, 0, 0);
    let dark_off_today = local_datetime(today, DARK_OFF_HOUR, 0, 0);
    let next_dark_on = if dark_on_today > now {
        dark_on_today
    } else {
        local_datetime(tomorrow, DARK_ON_HOUR, 0, 0)
    };
    let next_dark_off = if dark_off_today > now {
        dark_off_today
    } else {
        local_datetime(tomorrow, DARK_OFF_HOUR, 0, 0)
    };

    SolarStatus {
        location,
        sunrise,
        sunset,
        is_night,
        is_dark: in_dark_window(now),
        next_sunrise,
        next_sunset,
        next_dark_on,
        next_dark_off,
    }
}

/// Whether `now` is inside the 23:00-06:00 dark-hint window. The clock alone
/// decides it, so it is known before any location is.
pub fn in_dark_window(now: DateTime<Local>) -> bool {
    now.hour() >= DARK_ON_HOUR || now.hour() < DARK_OFF_HOUR
}

/// Start of the schedule window `now` falls in. Windows switch at the
/// dark-hint edges: 23:00 opens the dark window, 06:00 opens the light one.
/// A manual dark_hint write recorded at or after this instant outranks the
/// schedule until the next edge.
pub fn dark_window_start(now: DateTime<Local>) -> DateTime<Local> {
    let today = now.date_naive();
    if now.hour() >= DARK_ON_HOUR {
        local_datetime(today, DARK_ON_HOUR, 0, 0)
    } else if now.hour() < DARK_OFF_HOUR {
        let yesterday = today
            .checked_sub_days(Days::new(1))
            .expect("valid yesterday");
        local_datetime(yesterday, DARK_ON_HOUR, 0, 0)
    } else {
        local_datetime(today, DARK_OFF_HOUR, 0, 0)
    }
}

pub fn next_event(status: &SolarStatus) -> DateTime<Local> {
    [status.next_sunrise, status.next_sunset]
        .into_iter()
        .flatten()
        .chain([status.next_dark_on, status.next_dark_off])
        .min()
        .expect("dark schedule boundaries are always present")
}

pub fn sun_times(latitude: f64, longitude: f64, date: NaiveDate) -> DaySun {
    let day_of_year = f64::from(date.ordinal() as u16);
    let lng_hour = longitude / 15.0;

    let compute = |rising: bool| -> Result<f64, DaySun> {
        let base_hour = if rising { 6.0 } else { 18.0 };
        let t = day_of_year + (base_hour - lng_hour) / 24.0;
        let mean_anomaly = 0.9856 * t - 3.289;
        let true_longitude = (mean_anomaly
            + 1.916 * mean_anomaly.to_radians().sin()
            + 0.020 * (2.0 * mean_anomaly).to_radians().sin()
            + 282.634)
            .rem_euclid(360.0);

        let mut right_ascension = (0.91764 * true_longitude.to_radians().tan())
            .atan()
            .to_degrees();
        right_ascension +=
            (true_longitude / 90.0).floor() * 90.0 - (right_ascension / 90.0).floor() * 90.0;
        right_ascension /= 15.0;

        let sin_declination = 0.39782 * true_longitude.to_radians().sin();
        let cos_declination = sin_declination.asin().cos();
        let latitude_radians = latitude.to_radians();
        let cos_hour_angle = (90.833_f64.to_radians().cos()
            - sin_declination * latitude_radians.sin())
            / (cos_declination * latitude_radians.cos());
        if cos_hour_angle <= -1.0 {
            return Err(DaySun::PolarDay);
        }
        if cos_hour_angle >= 1.0 {
            return Err(DaySun::PolarNight);
        }

        let hour_angle_degrees = cos_hour_angle.acos().to_degrees();
        let hour_angle = if rising {
            (360.0 - hour_angle_degrees) / 15.0
        } else {
            hour_angle_degrees / 15.0
        };

        let local_mean_time = hour_angle + right_ascension - 0.06571 * t - 6.622;
        // Subtract lng_hour without re-wrapping: the UTC instant may land on an adjacent UTC day.
        Ok(local_mean_time.rem_euclid(24.0) - lng_hour)
    };

    let rising_hours = match compute(true) {
        Ok(hours) => hours,
        Err(polar) => return polar,
    };
    let setting_hours = match compute(false) {
        Ok(hours) => hours,
        Err(polar) => return polar,
    };

    let base = Utc
        .with_ymd_and_hms(date.year(), date.month(), date.day(), 0, 0, 0)
        .single()
        .expect("valid UTC date");
    let sunrise = base + duration_from_hours(rising_hours);
    let mut sunset = base + duration_from_hours(setting_hours);
    if sunset < sunrise {
        sunset += Duration::days(1);
    }

    DaySun::Normal { sunrise, sunset }
}

fn read_cached_location(path: &std::path::Path) -> Option<CachedLocation> {
    crate::fs_util::read_json_or_default::<Option<CachedLocation>>(path).ok().flatten()
}

fn write_cached_location(path: &std::path::Path, location: &CachedLocation) -> crate::Result<()> {
    crate::fs_util::write_json(path, location)
}

/// The place name for `location`, reverse-geocoded on first ask and cached
/// beside the coordinates it describes. GeoClue reports where we are, never
/// what it is called, and the forecast API answers coordinates alone.
pub fn resolve_place_name(location: Coordinates) -> Option<String> {
    let cache_path = location_cache_path().ok()?;

    let cached = read_cached_location(&cache_path);
    if let Some(cached) = &cached
        && let Some(place) = cached_place_for(cached, location)
    {
        return Some(place);
    }

    let place = reverse_geocode(location)?;
    let payload = CachedLocation::named(cached.as_ref(), location, place.clone());
    if let Err(error) = write_cached_location(&cache_path, &payload) {
        eprintln!(
            "warning: failed to cache place name at {}: {error}",
            cache_path.display()
        );
    }

    Some(place)
}

/// The cached name, but only when it describes `location`. A pinned host
/// never rewrites the cache on resolve, so without this check a name left
/// behind by an earlier fix would be printed beside coordinates it has
/// nothing to do with.
fn cached_place_for(cached: &CachedLocation, location: Coordinates) -> Option<String> {
    cached
        .describes(location)
        .then(|| cached.place.clone())
        .flatten()
}

fn reverse_geocode(location: Coordinates) -> Option<String> {
    let url = format!(
        "https://api.bigdatacloud.net/data/reverse-geocode-client?latitude={:.4}&longitude={:.4}&localityLanguage=en",
        location.latitude, location.longitude
    );
    let body = crate::cmd::output([
        "curl",
        "--fail",
        "--silent",
        "--show-error",
        "--connect-timeout",
        "4",
        "--max-time",
        "8",
        &url,
    ])
    .ok()?;
    parse_place(&body)
}

fn parse_place(body: &str) -> Option<String> {
    let data: serde_json::Value = serde_json::from_str(body).ok()?;
    let field = |key: &str| {
        data.get(key)
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };

    let town = field("city").or_else(|| field("locality"))?;

    // ISO 3166-2 ("US-CO"): the subdivision half tells same-named towns apart.
    match field("principalSubdivisionCode").and_then(|code| code.split('-').next_back()) {
        Some(region) => Some(format!("{town}, {region}")),
        None => Some(town.to_string()),
    }
}

fn query_geoclue() -> Option<Coordinates> {
    // `where-am-i` exits 0 at its own --timeout; the outer one is a longer backstop, or a good fix reads as a failure.
    let output = Command::new("timeout")
        .args(["20", "where-am-i", "--timeout", "10"])
        .output()
        .ok()?;

    parse_where_am_i(&String::from_utf8_lossy(&output.stdout))
}

fn parse_where_am_i(stdout: &str) -> Option<Coordinates> {
    let mut latitude = None;
    let mut longitude = None;

    for line in stdout.lines() {
        let lower = line.to_ascii_lowercase();
        if lower.contains("latitude") {
            latitude = parse_coordinate_line(line);
        } else if lower.contains("longitude") {
            longitude = parse_coordinate_line(line);
        }
    }

    validated_coordinates(latitude?, longitude?)
}

/// The host's declared coordinates, or `None` when unset or unusable. A
/// malformed pin warns and falls through to the normal resolution order
/// rather than failing: degradation here must never be fatal.
fn pinned_location() -> Option<Coordinates> {
    let raw = env::var(LOCATION_PIN_ENV).ok()?;
    if raw.trim().is_empty() {
        return None;
    }

    let location = parse_location_pin(&raw);
    if location.is_none() {
        eprintln!(
            "warning: ignoring {LOCATION_PIN_ENV}={raw:?}; expected \"<latitude>,<longitude>\""
        );
    }

    location
}

fn parse_location_pin(value: &str) -> Option<Coordinates> {
    let (latitude, longitude) = value.split_once(',')?;
    validated_coordinates(
        latitude.trim().parse().ok()?,
        longitude.trim().parse().ok()?,
    )
}

fn validated_coordinates(latitude: f64, longitude: f64) -> Option<Coordinates> {
    if !latitude.is_finite() || !longitude.is_finite() {
        return None;
    }
    if !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
        return None;
    }

    Some(Coordinates {
        latitude,
        longitude,
    })
}

fn parse_coordinate_line(line: &str) -> Option<f64> {
    line.split(':')
        .next_back()?
        .trim()
        .trim_end_matches('\u{00b0}')
        .parse()
        .ok()
}

fn local_datetime(date: NaiveDate, hour: u32, minute: u32, second: u32) -> DateTime<Local> {
    let naive = date
        .and_hms_opt(hour, minute, second)
        .expect("valid local time fallback");
    match Local.from_local_datetime(&naive) {
        LocalResult::Single(dt) => dt,
        LocalResult::Ambiguous(dt, _) => dt,
        // DST gap: the wall-clock time does not exist; one hour later lands past it.
        LocalResult::None => match Local.from_local_datetime(&(naive + Duration::hours(1))) {
            LocalResult::Single(dt) | LocalResult::Ambiguous(dt, _) => dt,
            LocalResult::None => Local.from_utc_datetime(&naive),
        },
    }
}

fn duration_from_hours(hours: f64) -> Duration {
    Duration::microseconds((hours * 3_600_000_000.0).round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{ScopedEnvVar, TempDir, env_lock};
    use std::fs;

    #[test]
    fn where_am_i_output_parses_through_its_startup_noise() {
        let stdout = concat!(
            "\n(where-am-i:218237): GLib-CRITICAL **: 22:07:31.424: ",
            "g_atomic_ref_count_dec: assertion 'old_value > 0' failed\n",
            "Client object: /org/freedesktop/GeoClue2/Client/22\n",
            "\nNew location:\n",
            "Latitude:    40.508100\u{00b0}\n",
            "Longitude:   -74.637400\u{00b0}\n",
            "Accuracy:    25000 meters\n",
            "Description: ipf fallback (from WiFi data)\n",
        );

        let location = parse_where_am_i(stdout).expect("coordinates");
        assert!((location.latitude - 40.5081).abs() < 1e-6);
        assert!((location.longitude - -74.6374).abs() < 1e-6);
    }

    #[test]
    fn where_am_i_output_without_a_fix_yields_nothing() {
        assert!(parse_where_am_i("Client object: /org/freedesktop/GeoClue2/Client/3\n").is_none());
    }

    #[test]
    fn place_pairs_the_town_with_its_subdivision_code() {
        let body = r#"{"city":"College Station","locality":"Bryan",
            "principalSubdivision":"Texas","principalSubdivisionCode":"US-TX"}"#;
        assert_eq!(parse_place(body).as_deref(), Some("College Station, TX"));
    }

    #[test]
    fn place_falls_back_to_the_locality_and_omits_a_missing_subdivision() {
        let body = r#"{"city":"","locality":"Bryan"}"#;
        assert_eq!(parse_place(body).as_deref(), Some("Bryan"));
    }

    #[test]
    fn place_over_open_water_yields_nothing() {
        let body = r#"{"city":"","locality":"","countryCode":""}"#;
        assert!(parse_place(body).is_none());
    }

    fn sample_location(date: NaiveDate) -> Coordinates {
        // Keeps the sunrise/sunset window assertions stable under any `TZ`.
        let local_noon = local_datetime(date, 12, 0, 0);
        let offset_hours = f64::from(local_noon.offset().local_minus_utc()) / 3600.0;

        Coordinates {
            latitude: DEFAULT_LATITUDE,
            longitude: offset_hours * 15.0,
        }
    }

    #[test]
    fn sun_times_return_a_same_day_sunrise_and_later_sunset() {
        let date = NaiveDate::from_ymd_opt(2026, 4, 10).expect("valid date");
        let DaySun::Normal { sunrise, sunset } =
            sun_times(DEFAULT_LATITUDE, DEFAULT_LONGITUDE, date)
        else {
            panic!("mid-latitude day has sunrise and sunset");
        };

        assert_eq!(sunrise.date_naive(), date);
        assert!(sunset > sunrise);
        assert!(sunset - sunrise > Duration::hours(6));
    }

    #[test]
    fn sun_times_assign_far_eastern_events_to_the_requested_local_day() {
        // Past +90°E the rising UT wraps past midnight; events must still land on the local day.
        let date = NaiveDate::from_ymd_opt(2026, 6, 10).expect("valid date");
        let offset = chrono::FixedOffset::east_opt(8 * 3600).expect("valid +08:00 offset");
        let DaySun::Normal { sunrise, sunset } = sun_times(31.0, 120.0, date) else {
            panic!("mid-latitude day has sunrise and sunset");
        };

        assert_eq!(sunrise.with_timezone(&offset).date_naive(), date);
        assert_eq!(sunset.with_timezone(&offset).date_naive(), date);
        assert!(sunset > sunrise);
        assert!(sunset - sunrise > Duration::hours(6));
    }

    #[test]
    fn status_for_now_before_dark_off_is_night_and_dark() {
        let date = NaiveDate::from_ymd_opt(2026, 1, 10).expect("valid date");
        let location = sample_location(date);
        let dark_off = local_datetime(date, DARK_OFF_HOUR, 0, 0);
        let now = dark_off - Duration::minutes(30);

        let status = status_for_now(now, location);

        assert!(status.is_night);
        assert!(status.is_dark);
        assert_eq!(status.next_dark_off, dark_off);
        assert_eq!(next_event(&status), dark_off);
    }

    #[test]
    fn status_for_now_after_dark_off_before_sunrise_is_night_but_not_dark() {
        let date = NaiveDate::from_ymd_opt(2026, 1, 10).expect("valid date");
        let location = sample_location(date);
        let DaySun::Normal {
            sunrise: sunrise_utc,
            ..
        } = sun_times(location.latitude, location.longitude, date)
        else {
            panic!("mid-latitude day has sunrise");
        };
        let sunrise = sunrise_utc.with_timezone(&Local);
        let now = local_datetime(date, DARK_OFF_HOUR, 30, 0);

        let status = status_for_now(now, location);

        assert!(status.is_night);
        assert!(!status.is_dark);
        assert_eq!(next_event(&status), sunrise);
    }

    #[test]
    fn status_for_now_after_sunset_waits_for_dark_hint_cutover() {
        let date = NaiveDate::from_ymd_opt(2026, 4, 10).expect("valid date");
        let location = sample_location(date);
        let DaySun::Normal {
            sunset: sunset_utc, ..
        } = sun_times(location.latitude, location.longitude, date)
        else {
            panic!("mid-latitude day has sunset");
        };
        let sunset = sunset_utc.with_timezone(&Local);
        let now = sunset + Duration::minutes(30);

        let status = status_for_now(now, location);
        let dark_on = local_datetime(date, DARK_ON_HOUR, 0, 0);

        assert!(status.is_night);
        assert!(!status.is_dark);
        assert_eq!(status.next_dark_on, dark_on);
        assert_eq!(next_event(&status), dark_on);
    }

    #[test]
    fn resolve_location_prefers_cached_coordinates() {
        let _lock = env_lock();
        let _clear_pin = ScopedEnvVar::unset(LOCATION_PIN_ENV);
        let temp_dir = TempDir::new("desktopctl-solar-cache").expect("temp dir");
        let _cache_home = ScopedEnvVar::set("XDG_CACHE_HOME", temp_dir.path().as_os_str());
        let cache_path = temp_dir.path().join("desktopctl/location.json");
        fs::create_dir_all(cache_path.parent().expect("cache parent")).expect("create cache dir");
        fs::write(
            &cache_path,
            format!(
                r#"{{"latitude":12.34,"longitude":56.78,"fixed_at":{}}}"#,
                unix_now()
            ),
        )
        .expect("write cache");

        let location = resolve_location().expect("location should resolve");

        assert!((location.latitude - 12.34).abs() < f64::EPSILON);
        assert!((location.longitude - 56.78).abs() < f64::EPSILON);
    }

    #[test]
    fn polar_days_and_nights_have_no_sun_transitions() {
        let summer = NaiveDate::from_ymd_opt(2026, 6, 21).expect("valid date");
        assert_eq!(sun_times(70.0, 20.0, summer), DaySun::PolarDay);
        let summer_status = status_for_now(
            local_datetime(summer, 1, 0, 0),
            Coordinates {
                latitude: 70.0,
                longitude: 20.0,
            },
        );
        assert!(!summer_status.is_night);
        assert!(summer_status.sunrise.is_none());
        assert!(summer_status.sunset.is_none());
        assert_eq!(
            next_event(&summer_status),
            local_datetime(summer, DARK_OFF_HOUR, 0, 0)
        );

        let winter = NaiveDate::from_ymd_opt(2026, 12, 21).expect("valid date");
        assert_eq!(sun_times(70.0, 20.0, winter), DaySun::PolarNight);
        let winter_status = status_for_now(
            local_datetime(winter, 12, 0, 0),
            Coordinates {
                latitude: 70.0,
                longitude: 20.0,
            },
        );
        assert!(winter_status.is_night);
        assert!(winter_status.sunrise.is_none());
        assert!(winter_status.sunset.is_none());
    }

    #[test]
    fn post_midnight_yesterday_sunset_keeps_daylight_and_next_sunset() {
        let solstice = NaiveDate::from_ymd_opt(2026, 6, 21).expect("valid date");
        let local_noon = local_datetime(solstice, 12, 0, 0);
        let offset_hours = f64::from(local_noon.offset().local_minus_utc()) / 3600.0;
        // Shift west by 3h from the local meridian at 64 deg N so June sunset occurs past 00:00 next day.
        let mut longitude = (offset_hours - 3.0) * 15.0;
        if longitude < -180.0 {
            longitude += 360.0;
        }
        let location = Coordinates {
            latitude: 64.0,
            longitude,
        };
        let DaySun::Normal {
            sunset: sunset_utc, ..
        } = sun_times(location.latitude, location.longitude, solstice)
        else {
            panic!("sub-arctic summer solstice has sunrise and sunset");
        };
        let sunset_local = sunset_utc.with_timezone(&Local);
        let just_before_sunset = sunset_local - Duration::minutes(10);
        assert!(just_before_sunset.date_naive() > solstice);

        let status = status_for_now(just_before_sunset, location);
        assert!(!status.is_night);
        assert_eq!(status.next_sunset, Some(sunset_local));
    }

    #[test]
    fn next_dark_edges_preserve_wall_clock_hours() {
        for (month, day) in [(3, 7), (3, 8), (11, 1), (11, 2)] {
            let date = NaiveDate::from_ymd_opt(2026, month, day).expect("valid date");
            let status = status_for_now(
                local_datetime(date, 23, 30, 0),
                Coordinates {
                    latitude: DEFAULT_LATITUDE,
                    longitude: DEFAULT_LONGITUDE,
                },
            );
            assert_eq!(status.next_dark_on.hour(), DARK_ON_HOUR);
            assert_eq!(status.next_dark_off.hour(), DARK_OFF_HOUR);
            assert_eq!(
                dark_window_start(local_datetime(date, 2, 0, 0)).hour(),
                DARK_ON_HOUR
            );
        }
    }

    #[test]
    fn location_pin_parses_a_latitude_longitude_pair() {
        let location = parse_location_pin(" 42.4440 , -76.5019 ").expect("coordinates");
        assert!((location.latitude - 42.4440).abs() < 1e-6);
        assert!((location.longitude - -76.5019).abs() < 1e-6);
    }

    #[test]
    fn location_pin_rejects_malformed_and_out_of_range_values() {
        assert!(parse_location_pin("42.4440").is_none());
        assert!(parse_location_pin("north,west").is_none());
        assert!(parse_location_pin("42.4440,").is_none());
        assert!(parse_location_pin("91.0,-76.5019").is_none());
    }

    #[test]
    fn cached_place_is_reused_only_for_the_fix_it_describes() {
        let cached = CachedLocation {
            latitude: 39.6002,
            longitude: -104.89,
            fixed_at: None,
            place: Some("Greenwood Village, CO".to_string()),
        };

        assert_eq!(
            cached_place_for(
                &cached,
                Coordinates {
                    latitude: 39.6002,
                    longitude: -104.89,
                },
            )
            .as_deref(),
            Some("Greenwood Village, CO"),
        );
        assert!(
            cached_place_for(
                &cached,
                Coordinates {
                    latitude: 42.4440,
                    longitude: -76.5019,
                },
            )
            .is_none()
        );
    }

    #[test]
    fn cached_fix_is_fresh_only_within_the_max_age_of_its_own_timestamp() {
        let max_age = LOCATION_CACHE_MAX_AGE.as_secs();
        let fix = |fixed_at| CachedLocation {
            latitude: 1.0,
            longitude: 2.0,
            fixed_at,
            place: None,
        };

        assert!(fix(Some(1_000)).is_fresh(1_000 + max_age));
        assert!(!fix(Some(1_000)).is_fresh(1_001 + max_age));
        assert!(!fix(Some(2_000)).is_fresh(1_000));
        assert!(!fix(None).is_fresh(1_000));
    }

    #[test]
    fn naming_a_fix_keeps_its_age_and_a_different_fix_never_inherits_one() {
        let previous = CachedLocation {
            latitude: 1.0,
            longitude: 2.0,
            fixed_at: Some(1_000),
            place: None,
        };
        let same = Coordinates {
            latitude: 1.0,
            longitude: 2.0,
        };
        let elsewhere = Coordinates {
            latitude: 3.0,
            longitude: 4.0,
        };

        let named = CachedLocation::named(Some(&previous), same, "Here".to_owned());
        assert_eq!(named.fixed_at, Some(1_000));
        assert_eq!(named.place.as_deref(), Some("Here"));
        let named = CachedLocation::named(Some(&previous), elsewhere, "There".to_owned());
        assert_eq!(named.fixed_at, None);
    }

    #[test]
    fn dark_window_start_covers_both_edges() {
        let date = NaiveDate::from_ymd_opt(2026, 8, 17).expect("valid date");
        let next_date = NaiveDate::from_ymd_opt(2026, 8, 18).expect("valid date");
        let dark_on = local_datetime(date, DARK_ON_HOUR, 0, 0);
        let dark_off = local_datetime(date, DARK_OFF_HOUR, 0, 0);

        // 22:59 is still the day window that opened at 06:00.
        assert_eq!(dark_window_start(local_datetime(date, 22, 59, 0)), dark_off);
        // 23:00 opens the dark window.
        assert_eq!(dark_window_start(local_datetime(date, 23, 0, 0)), dark_on);
        // 05:59 the next morning is still yesterday's dark window.
        assert_eq!(
            dark_window_start(local_datetime(next_date, 5, 59, 0)),
            dark_on
        );
        // 06:00 opens the light window.
        assert_eq!(
            dark_window_start(local_datetime(next_date, 6, 0, 0)),
            local_datetime(next_date, DARK_OFF_HOUR, 0, 0)
        );
    }

    /// Up to the polar circles, where a day can hold no sunrise at all.
    #[test]
    fn days_and_nights_alternate_at_every_latitude_with_both() {
        let first = NaiveDate::from_ymd_opt(2024, 1, 1).expect("date");
        let mut failures = Vec::new();
        for latitude in -65..=65 {
            for longitude in (-180..=180).step_by(45) {
                let mut previous_sunset = None;
                for date in first.iter_days().take(731) {
                    let DaySun::Normal { sunrise, sunset } =
                        sun_times(f64::from(latitude), f64::from(longitude), date)
                    else {
                        failures.push(format!("{latitude},{longitude} {date}: polar"));
                        continue;
                    };
                    if sunrise >= sunset || previous_sunset.is_some_and(|before| before >= sunrise) {
                        failures.push(format!(
                            "{latitude},{longitude} {date}: {previous_sunset:?} {sunrise} {sunset}"
                        ));
                    }
                    previous_sunset = Some(sunset);
                }
            }
        }
        assert!(failures.is_empty(), "{}: {:#?}", failures.len(), &failures[..failures.len().min(6)]);
    }

    #[test]
    fn the_next_event_is_ahead_and_the_dark_window_began_behind() {
        let start = Local.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).earliest().expect("local time");
        let location = Coordinates {
            latitude: DEFAULT_LATITUDE,
            longitude: DEFAULT_LONGITUDE,
        };
        for quarter_hours in 0..366 * 96 {
            let now = start + Duration::minutes(15 * quarter_hours);
            let status = status_for_now(now, location);
            let next = next_event(&status);
            assert!(next > now && next - now <= Duration::hours(24), "{now}");
            let opened = dark_window_start(now);
            assert!(opened <= now && now - opened <= Duration::hours(18), "{now}");
            assert_eq!(in_dark_window(opened), in_dark_window(now), "{now}");
        }
    }
}
