use std::{
    fmt, fs, io,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

use serde::Serialize;

use crate::Result;

const GAMMA: f64 = 2.2;
const STEP: f64 = 0.05;
const DIM_STEPS: u32 = 20;
const DIM_DELAY: Duration = Duration::from_millis(50);
const BACKLIGHT_ROOT: &str = "/sys/class/backlight";
const DDC_BRIGHTNESS_VCP: &str = "10";

/// DDC/CI displays are addressed by I2C bus rather than by `ddcutil` display
/// number: `--display` makes `ddcutil` re-enumerate every bus on each
/// invocation (~1s here), while `--bus` talks to the monitor directly (~0.1s).
#[derive(Clone, Debug)]
enum BrightnessDevice {
    Backlight(String),
    Ddc {
        bus: Option<u32>,
        connector: Option<String>,
        label: Option<String>,
    },
}

#[derive(Clone, Debug)]
struct BrightnessState {
    device: BrightnessDevice,
    current: u64,
    max: u64,
}

#[derive(Clone, Debug, Serialize)]
struct BrightnessDeviceStatus {
    available: bool,
    kind: &'static str,
    device: String,
    label: String,
    raw: u64,
    max: u64,
    fraction: f64,
    percent: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    connector: Option<String>,
}

#[derive(Serialize)]
struct BrightnessStatus {
    #[serde(flatten)]
    primary: BrightnessDeviceStatus,
    devices: Vec<BrightnessDeviceStatus>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DdcDisplay {
    bus: u32,
    connector: Option<String>,
    label: Option<String>,
}

pub fn status(json: bool) -> Result<()> {
    if json {
        let devices = available_device_statuses()?;
        let status = status_payload_for_devices(devices);
        println!("{}", serde_json::to_string(&status)?);
    } else {
        let state = resolve_state(None)?;
        let status = status_payload(&state)?;
        println!("{}: {}%", status.label, status.percent);
    }

    Ok(())
}

/// Compute the per-step raw values for the dim ramp. Both interpolation
/// endpoints use the device's display curve (gamma for backlight, linear for
/// DDC) so the per-step raw conversion is its exact inverse and the ramp moves
/// monotonically from `current` toward `target`.
fn dim_ramp_raw_values(device: &BrightnessDevice, current: u64, target: u64, max: u64) -> Vec<u64> {
    let current_perceived = device.raw_to_fraction(current, max);
    let target_perceived = device.raw_to_fraction(target, max);

    (0..DIM_STEPS)
        .map(|index| {
            let progress = (index + 1) as f64 / DIM_STEPS as f64;
            let perceived = current_perceived + (target_perceived - current_perceived) * progress;
            device.fraction_to_raw(perceived, max)
        })
        .collect()
}

/// A brightness level saved before dimming, restorable via [`restore_saved`].
#[derive(Clone, Debug)]
pub(crate) struct SavedLevel {
    device: BrightnessDevice,
    raw: u64,
}

pub(crate) fn resolve_device_key(device: Option<&str>) -> Result<String> {
    Ok(resolve_device(device)?.to_string())
}

pub(crate) fn status_json() -> Result<serde_json::Value> {
    let devices = available_device_statuses()?;
    Ok(serde_json::to_value(status_payload_for_devices(devices))?)
}

/// The two halves of a subscriber's brightness snapshot. Split so the sysfs
/// half goes out immediately: enumerating DDC costs ~1s, and a slider that
/// waits on it is missing from the bar for that whole second.
pub(crate) fn backlight_snapshot() -> Result<serde_json::Value> {
    Ok(serde_json::to_value(backlight_device_statuses()?)?)
}

pub(crate) fn ddc_snapshot() -> Result<serde_json::Value> {
    Ok(serde_json::to_value(ddc_device_statuses()?)?)
}

pub(crate) fn set_core(device: Option<&str>, percent: u16) -> Result<serde_json::Value> {
    let state = resolve_state(device)?;
    let fraction = (percent as f64 / 100.0).clamp(0.0, 1.0);
    let raw = state.device.fraction_to_raw(fraction, state.max);

    set_raw(&state.device, raw)?;
    Ok(serde_json::to_value(status_payload(&BrightnessState {
        current: raw,
        ..state
    })?)?)
}

pub(crate) fn step_core(device: Option<&str>, direction: f64) -> Result<serde_json::Value> {
    let state = resolve_state(device)?;

    let raw = stepped_raw(&state.device, state.current, state.max, direction);

    set_raw(&state.device, raw)?;
    Ok(serde_json::to_value(status_payload(&BrightnessState {
        current: raw,
        ..state
    })?)?)
}

fn stepped_raw(device: &BrightnessDevice, current: u64, max: u64, direction: f64) -> u64 {
    let perceived = device.raw_to_fraction(current, max);
    let next = (perceived + (direction * STEP)).clamp(0.0, 1.0);
    let raw = device.fraction_to_raw(next, max);

    if direction > 0.0 {
        raw.max((current + 1).min(max))
    } else if direction < 0.0 {
        raw.min(current.saturating_sub(1)).max(device.lowest_raw())
    } else {
        raw
    }
}

fn dim_target_raw(device: &BrightnessDevice, current: u64, max: u64) -> u64 {
    let target_perceived = (device.raw_to_fraction(current, max) * 0.3).clamp(0.0, 1.0);
    device.fraction_to_raw(target_perceived, max)
}

/// Save the current level and ramp down, checking `abort` between steps.
/// Returns the saved level whether or not the ramp was aborted — the caller
/// owns it and decides when to restore.
pub(crate) fn dim_core(device: Option<&str>, abort: &AtomicBool) -> Result<SavedLevel> {
    let state = resolve_state(device)?;
    let saved = SavedLevel {
        device: state.device.clone(),
        raw: state.current,
    };

    let target = dim_target_raw(&state.device, state.current, state.max);
    if target >= state.current {
        return Ok(saved);
    }

    for raw in dim_ramp_raw_values(&state.device, state.current, target, state.max) {
        if abort.load(Ordering::Relaxed) {
            break;
        }

        set_raw(&state.device, raw)?;

        if abort.load(Ordering::Relaxed) {
            break;
        }

        thread::sleep(DIM_DELAY);
    }

    Ok(saved)
}

pub(crate) fn restore_saved(saved: &SavedLevel) -> Result<serde_json::Value> {
    set_raw(&saved.device, saved.raw)?;
    let state = read_state(saved.device.clone())?;
    Ok(serde_json::to_value(status_payload(&state)?)?)
}

fn resolve_state(device: Option<&str>) -> Result<BrightnessState> {
    if let Some(device) = device {
        let resolved = match parse_ddc_device(device) {
            Some(bus) => BrightnessDevice::Ddc {
                bus,
                connector: None,
                label: None,
            },
            None => BrightnessDevice::Backlight(device.to_owned()),
        };
        return read_state(resolved);
    }

    if let Some(name) = first_backlight_device()? {
        return read_state(BrightnessDevice::Backlight(name));
    }

    let ddc = BrightnessDevice::Ddc {
        bus: None,
        connector: None,
        label: None,
    };
    read_state(ddc).map_err(|_| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "no backlight or DDC/CI brightness device found",
        )
        .into()
    })
}

fn resolve_device(device: Option<&str>) -> Result<BrightnessDevice> {
    Ok(resolve_state(device)?.device)
}

fn first_backlight_device() -> Result<Option<String>> {
    Ok(backlight_devices()?.into_iter().next())
}

fn backlight_devices() -> Result<Vec<String>> {
    let entries = match fs::read_dir(BACKLIGHT_ROOT) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };

    let mut devices = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| crate::invalid_data("backlight device name is not valid UTF-8"))?;
        devices.push(name);
    }
    devices.sort();

    Ok(devices)
}

fn parse_ddc_device(device: &str) -> Option<Option<u32>> {
    if device == "ddc" {
        return Some(None);
    }

    device.strip_prefix("ddc:")?.parse().ok().map(Some)
}

fn read_state(device: BrightnessDevice) -> Result<BrightnessState> {
    match &device {
        BrightnessDevice::Backlight(name) => {
            let current = brightness_value(name, "g")?;
            let max = brightness_value(name, "m")?;
            ensure_nonzero_max(max)?;
            Ok(BrightnessState {
                device,
                current,
                max,
            })
        }
        BrightnessDevice::Ddc { bus, .. } => {
            let (current, max) = ddc_brightness_value(*bus)?;
            ensure_nonzero_max(max)?;
            Ok(BrightnessState {
                device,
                current,
                max,
            })
        }
    }
}

fn available_device_statuses() -> Result<Vec<BrightnessDeviceStatus>> {
    let mut statuses = backlight_device_statuses()?;
    statuses.extend(ddc_device_statuses()?);
    Ok(statuses)
}

fn backlight_device_statuses() -> Result<Vec<BrightnessDeviceStatus>> {
    let mut statuses = Vec::new();
    for device in backlight_devices()? {
        if let Ok(state) = read_state(BrightnessDevice::Backlight(device)) {
            statuses.push(status_payload(&state)?);
        }
    }
    Ok(statuses)
}

fn ddc_device_statuses() -> Result<Vec<BrightnessDeviceStatus>> {
    available_ddc_states().iter().map(status_payload).collect()
}

fn available_ddc_states() -> Vec<BrightnessState> {
    match detected_ddc_devices() {
        Ok(devices) => devices
            .into_iter()
            .filter_map(|device| read_state(device).ok())
            .collect(),
        // Only a failed `detect` leaves anything to guess at; a busless probe re-runs the same enumeration.
        Err(_) => read_state(BrightnessDevice::Ddc {
            bus: None,
            connector: None,
            label: None,
        })
        .into_iter()
        .collect(),
    }
}

fn status_payload_for_devices(devices: Vec<BrightnessDeviceStatus>) -> BrightnessStatus {
    let primary = devices
        .first()
        .cloned()
        .unwrap_or_else(|| BrightnessDeviceStatus {
            available: false,
            kind: "",
            device: String::new(),
            label: String::new(),
            raw: 0,
            max: 0,
            fraction: 0.0,
            percent: 0,
            connector: None,
        });

    BrightnessStatus { primary, devices }
}

fn status_payload(state: &BrightnessState) -> Result<BrightnessDeviceStatus> {
    let device = state.device.to_string();
    let fraction = state.device.raw_to_fraction(state.current, state.max).clamp(0.0, 1.0);
    let (kind, label, connector) = match &state.device {
        BrightnessDevice::Backlight(name) => ("backlight", name.replace('_', " "), None),
        BrightnessDevice::Ddc {
            connector, label, ..
        } => (
            "ddc",
            ddc_label(label.as_deref(), connector.as_deref()),
            connector.clone(),
        ),
    };
    Ok(BrightnessDeviceStatus {
        available: true,
        kind,
        device,
        label,
        raw: state.current,
        max: state.max,
        fraction,
        percent: (fraction * 100.0).round() as u64,
        connector,
    })
}

fn ddc_label(label: Option<&str>, connector: Option<&str>) -> String {
    let label = label.map(str::trim).filter(|label| !label.is_empty());
    match (label, connector) {
        (Some(label), Some(connector)) => format!("{label} ({connector})"),
        (Some(label), None) => label.to_owned(),
        (None, Some(connector)) => format!("DDC/CI {connector}"),
        (None, None) => "DDC/CI monitor".to_owned(),
    }
}

fn brightness_value(device: &str, arg: &str) -> Result<u64> {
    Ok(brightnessctl(device, &[arg])?.trim().parse()?)
}

fn brightnessctl(device: &str, args: &[&str]) -> Result<String> {
    let mut command = Vec::with_capacity(args.len() + 3);
    command.extend(["brightnessctl", "--device", device]);
    command.extend(args.iter().copied());
    crate::cmd::output(command)
}

fn set_raw(device: &BrightnessDevice, raw: u64) -> Result<()> {
    match device {
        BrightnessDevice::Backlight(name) => {
            brightnessctl(name, &["s", &raw.to_string()])?;
        }
        BrightnessDevice::Ddc { bus, .. } => {
            ddcutil(*bus, &["setvcp", DDC_BRIGHTNESS_VCP, &raw.to_string()])?;
        }
    }

    Ok(())
}

fn ddc_brightness_value(bus: Option<u32>) -> Result<(u64, u64)> {
    let stdout = ddcutil(bus, &["getvcp", DDC_BRIGHTNESS_VCP])?;
    parse_ddc_brightness(&stdout).ok_or_else(|| {
        crate::invalid_data(format!(
            "could not parse ddcutil brightness output: {}",
            stdout.trim()
        ))
        .into()
    })
}

/// Per-bus reads and writes skip the initial DDC handshake: the bus came from a
/// `detect` that already proved DDC works there, and re-proving it costs more
/// than the operation itself (a `setvcp` drops from ~0.15s to ~0.08s). Only
/// `detect` itself still runs the checks, since classifying which buses are
/// usable is exactly the job they do.
///
/// Values written are left verified. `--noverify` saves ~15ms, far below
/// perception, and verification failure is what surfaces a monitor silently
/// clamping a value back to the shell.
fn ddcutil(bus: Option<u32>, args: &[&str]) -> Result<String> {
    let bus = bus.map(|bus| bus.to_string());
    let mut command = Vec::with_capacity(args.len() + 4);
    command.push("ddcutil");
    if let Some(bus) = &bus {
        command.extend(["--bus", bus]);
    }
    command.push("--skip-ddc-checks");
    command.extend(args.iter().copied());
    crate::cmd::output(command)
}

fn detected_ddc_devices() -> Result<Vec<BrightnessDevice>> {
    let stdout = crate::cmd::output(["ddcutil", "detect", "--brief"])?;
    Ok(parse_ddc_detect_brief(&stdout)
        .into_iter()
        .map(|display| BrightnessDevice::Ddc {
            bus: Some(display.bus),
            connector: display.connector,
            label: display.label,
        })
        .collect())
}

/// Split `ddcutil detect --brief` into its unindented blocks and keep only the
/// ones headed by `Display <n>`. Blocks headed by `Invalid display` describe
/// buses that fail DDC checks (a laptop eDP panel, typically); they are dropped
/// wholesale so their bus and connector cannot leak into a usable display.
fn parse_ddc_detect_brief(output: &str) -> Vec<DdcDisplay> {
    let mut displays = Vec::new();
    let mut block: Vec<&str> = Vec::new();
    let mut usable = false;

    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        if line.starts_with([' ', '\t']) {
            block.push(trimmed);
            continue;
        }

        if usable {
            displays.extend(ddc_display_from_block(&block));
        }
        block.clear();
        usable = trimmed.starts_with("Display ");
    }

    if usable {
        displays.extend(ddc_display_from_block(&block));
    }

    displays
}

fn ddc_display_from_block(lines: &[&str]) -> Option<DdcDisplay> {
    let mut bus = None;
    let mut connector = None;
    let mut monitor = None;
    let mut model = None;

    for line in lines {
        if let Some(value) = field_value(line, "I2C bus:") {
            bus = parse_i2c_bus(value);
        } else if let Some(value) = field_value(line, "DRM connector:") {
            connector = normalize_drm_connector(value);
        } else if let Some(value) = field_value(line, "Monitor:") {
            monitor = nonempty_string(value);
        } else if let Some(value) = field_value(line, "Model:") {
            model = nonempty_string(value);
        }
    }

    Some(DdcDisplay {
        bus: bus?,
        connector,
        label: monitor.or(model),
    })
}

fn parse_i2c_bus(value: &str) -> Option<u32> {
    value.trim().rsplit_once("i2c-")?.1.trim().parse().ok()
}

fn field_value<'a>(line: &'a str, field: &str) -> Option<&'a str> {
    line.strip_prefix(field).map(str::trim)
}

fn nonempty_string(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn normalize_drm_connector(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("unknown") {
        return None;
    }

    let base = trimmed.rsplit('/').next().unwrap_or(trimmed);
    if let Some(without_card) = strip_card_prefix(base) {
        return Some(without_card.to_owned());
    }

    Some(base.to_owned())
}

fn strip_card_prefix(value: &str) -> Option<&str> {
    let rest = value.strip_prefix("card")?;
    let digit_count = rest.chars().take_while(|ch| ch.is_ascii_digit()).count();
    let rest = rest.get(digit_count..)?;
    rest.strip_prefix('-')
}

fn parse_ddc_brightness(output: &str) -> Option<(u64, u64)> {
    if let (Some(current), Some(max)) = (
        number_after(output, "current value ="),
        number_after(output, "max value ="),
    ) {
        return Some((current, max));
    }

    let numbers: Vec<u64> = output
        .split(|ch: char| !ch.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse().ok())
        .collect();

    if numbers.len() >= 2 {
        Some((numbers[numbers.len() - 2], numbers[numbers.len() - 1]))
    } else {
        None
    }
}

fn number_after(text: &str, marker: &str) -> Option<u64> {
    let tail = text.split_once(marker)?.1.trim_start();
    let digits: String = tail.chars().take_while(|ch| ch.is_ascii_digit()).collect();
    digits.parse().ok()
}

fn ensure_nonzero_max(max: u64) -> Result<()> {
    if max == 0 {
        return Err(io::Error::other("brightness maximum is zero").into());
    }

    Ok(())
}

impl BrightnessDevice {
    /// Backlights are perceived on a gamma curve; DDC monitors apply their own.
    fn gamma(&self) -> f64 {
        match self {
            BrightnessDevice::Backlight(_) => GAMMA,
            BrightnessDevice::Ddc { .. } => 1.0,
        }
    }

    /// Raw 0 turns a laptop panel's light off; a DDC monitor stays lit.
    fn lowest_raw(&self) -> u64 {
        match self {
            BrightnessDevice::Backlight(_) => 1,
            BrightnessDevice::Ddc { .. } => 0,
        }
    }

    fn raw_to_fraction(&self, raw: u64, max: u64) -> f64 {
        (raw as f64 / max as f64).powf(1.0 / self.gamma())
    }

    fn fraction_to_raw(&self, fraction: f64, max: u64) -> u64 {
        let raw = (max as f64 * fraction.clamp(0.0, 1.0).powf(self.gamma())).round() as u64;
        raw.clamp(self.lowest_raw(), max)
    }
}

impl fmt::Display for BrightnessDevice {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BrightnessDevice::Backlight(device) => write!(formatter, "{device}"),
            BrightnessDevice::Ddc { bus: Some(bus), .. } => write!(formatter, "ddc:{bus}"),
            BrightnessDevice::Ddc { bus: None, .. } => write!(formatter, "ddc"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coarse_backlight_step_never_stalls_at_zero_and_dim_keeps_min_floor() {
        let device = BrightnessDevice::Backlight("intel_backlight".to_owned());
        assert_eq!(stepped_raw(&device, 0, 100, 1.0), 1);
        assert_eq!(stepped_raw(&device, 100, 100, 1.0), 100);
        assert!(dim_target_raw(&device, 1, 100) >= 1);
        assert_eq!(dim_target_raw(&device, 100, 100), 7);
    }

    #[test]
    fn parse_ddc_detect_brief_extracts_valid_displays_and_skips_invalid_blocks() {
        let output = r#"
Display 1
   I2C bus:             /dev/i2c-9
   DRM connector:       card1-HDMI-A-1
   Monitor:             BNQ ZOWIE XL LCD

Invalid display
   I2C bus:             /dev/i2c-12
   DRM connector:       card1-eDP-1
   Monitor:             LGD::

Display 2
   I2C bus:             /dev/i2c-10
   DRM connector:       card1-DP-3
   EDID synopsis:
      Model:            UltraFine
"#;

        assert_eq!(
            parse_ddc_detect_brief(output),
            vec![
                DdcDisplay {
                    bus: 9,
                    connector: Some("HDMI-A-1".to_owned()),
                    label: Some("BNQ ZOWIE XL LCD".to_owned()),
                },
                DdcDisplay {
                    bus: 10,
                    connector: Some("DP-3".to_owned()),
                    label: Some("UltraFine".to_owned()),
                },
            ]
        );
    }

    #[test]
    fn parse_ddc_brightness_accepts_default_output() {
        let output = "VCP code 0x10 (Brightness): current value =    42, max value =   100";
        assert_eq!(parse_ddc_brightness(output), Some((42, 100)));
    }

    #[test]
    fn normalize_drm_connector_strips_card_prefix() {
        assert_eq!(
            normalize_drm_connector("card0-eDP-1"),
            Some("eDP-1".to_owned())
        );
        assert_eq!(
            normalize_drm_connector("/sys/class/drm/card1-DP-2"),
            Some("DP-2".to_owned())
        );
        assert_eq!(normalize_drm_connector("unknown"), None);
    }

    #[test]
    fn ddc_dim_ramp_descends_monotonically_to_the_raw_target() {
        let device = BrightnessDevice::Ddc {
            bus: None,
            connector: None,
            label: None,
        };
        let current = 80;
        let target = 24; // floor(80 * 0.3)

        let ramp = dim_ramp_raw_values(&device, current, target, 100);

        assert_eq!(ramp.len(), DIM_STEPS as usize);
        assert!(ramp.first().is_some_and(|raw| *raw <= current));
        assert!(ramp.windows(2).all(|pair| pair[1] <= pair[0]));
        assert_eq!(ramp.last(), Some(&target));
    }

    #[test]
    fn backlight_dim_ramp_descends_monotonically_in_raw_space() {
        let device = BrightnessDevice::Backlight("intel_backlight".to_owned());
        let current = 80;
        let target = 24;

        let ramp = dim_ramp_raw_values(&device, current, target, 100);

        assert!(ramp.first().is_some_and(|raw| *raw <= current));
        assert!(ramp.windows(2).all(|pair| pair[1] <= pair[0]));
        assert!(ramp.last().is_some_and(|raw| *raw <= target));
    }

    /// Every raw level of every small range, and of the ranges real panels use.
    #[test]
    fn every_level_round_trips_steps_and_dims_without_leaving_its_range() {
        let backlight = BrightnessDevice::Backlight("panel".to_owned());
        let ddc = BrightnessDevice::Ddc {
            bus: None,
            connector: None,
            label: None,
        };
        for max in (1..=300).chain([512, 4095, 19_200]) {
            for (device, floor) in [(&backlight, 1), (&ddc, 0)] {
                for raw in floor..=max {
                    let context = format!("{device} {raw}/{max}");
                    let fraction = device.raw_to_fraction(raw, max);
                    assert_eq!(device.fraction_to_raw(fraction, max), raw, "{context}");

                    let up = stepped_raw(device, raw, max, 1.0);
                    let down = stepped_raw(device, raw, max, -1.0);
                    assert!(up <= max && (up > raw || raw == max), "{context} up {up}");
                    assert!(
                        down >= floor && (down < raw || raw == floor),
                        "{context} down {down}"
                    );

                    let target = dim_target_raw(device, raw, max);
                    if target < raw && raw % 7 == 0 {
                        let ramp = dim_ramp_raw_values(device, raw, target, max);
                        assert!(ramp.is_sorted_by(|a, b| a >= b), "{context} {ramp:?}");
                        assert_eq!(ramp.last(), Some(&target), "{context}");
                    }
                }
            }
        }
    }
}
