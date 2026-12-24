mod activation;
mod airdrop;
mod airpods;
mod bridge;
mod brightness;
mod cmd;
mod daemon;
mod db;
mod displays;
mod fn_lock;
mod fs_util;
mod hypr;
mod ipc;
mod l2cap;
mod launch;
mod network;
mod night_light;
mod paths;
mod proc_util;
mod session;
mod solar;
#[cfg(test)]
mod test_support;
mod theme;
mod wayland_clipboard;

use clap::{Args, Parser, Subcommand};
use std::{path::PathBuf, process::ExitCode};

#[derive(Debug, Parser)]
#[command(
    name = "desktopctl",
    version,
    about = "Unified desktop daemon and CLI for the dotfiles desktop stack",
    long_about = None,
    arg_required_else_help = true,
    subcommand_required = true,
    propagate_version = true
)]
struct Cli {
    #[command(subcommand)]
    command: TopLevelCommand,
}

#[derive(Debug, Subcommand)]
enum TopLevelCommand {
    /// Start the desktop daemon or inspect a running daemon.
    Daemon {
        #[command(subcommand)]
        command: Option<DaemonCommand>,
    },
    /// Apply and inspect desktop theme state.
    #[command(subcommand)]
    Theme(ThemeCommand),
    /// Control brightness helpers and display state.
    #[command(subcommand)]
    Brightness(BrightnessCommand),
    /// Run Hyprland helper commands.
    #[command(subcommand)]
    Hypr(HyprCommand),
    /// Export cursor variables and launch Quickshell, replacing a running one.
    LaunchQuickshell,
    /// Inspect and diagnose the network link.
    #[command(subcommand)]
    Network(network::NetworkCommand),
    /// Inspect and control night-light override state.
    #[command(subcommand)]
    NightLight(NightLightCommand),
    /// Restore the previous session's windows.
    #[command(subcommand)]
    Session(SessionCommand),
    /// Inspect solar scheduling state.
    #[command(subcommand)]
    Sun(SunCommand),
    /// Receive from and share to iPhones over AirDrop.
    #[command(subcommand, name = "airdrop")]
    AirDrop(AirDropCommand),
    /// Inspect and control connected AirPods.
    #[command(subcommand, name = "airpods")]
    AirPods(AirPodsCommand),
    /// Start or stop the desktop host's heater miners.
    #[command(subcommand)]
    Heater(HeaterCommand),
    /// Run a command that may activate a new generation, then reload what it changed.
    Activate {
        #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
        command: Vec<String>,
    },
    /// Announce the laptop top row's mode; Hyprland runs this on Fn+Esc.
    FnLock,
    /// Remote-UX SSH bridge (browser open, clipboard server, cwd, upload).
    #[command(subcommand)]
    Bridge(bridge::BridgeCommand),
}

#[derive(Debug, Subcommand)]
pub(crate) enum ThemeCommand {
    /// Apply all theme targets.
    All(WaitDaemonArgs),
    /// Apply all sync-safe targets for activation-time usage.
    Sync,
    /// Apply color-dependent targets.
    Colors(WaitDaemonArgs),
    /// Apply only the wallpaper target.
    Wallpaper(WaitDaemonArgs),
    /// Apply only the cursor target.
    Cursor(WaitDaemonArgs),
    /// Apply font-dependent targets.
    Fonts(WaitDaemonArgs),
    /// Apply one target by registry name.
    Target {
        /// Target name from the theme registry.
        name: String,
        #[command(flatten)]
        wait: WaitDaemonArgs,
    },
    /// Update one theme-state key and apply affected targets.
    Set {
        /// Theme state key to update.
        key: String,
        /// New value for the provided key.
        #[arg(allow_hyphen_values = true)]
        value: String,
        #[command(flatten)]
        wait: WaitDaemonArgs,
    },
    /// Load a preset and apply the targets its keys affect.
    Preset {
        /// Name of the preset to operate on.
        name: String,
        #[command(flatten)]
        wait: WaitDaemonArgs,
    },
    /// Save a preset from a JSON patch payload.
    SavePreset {
        /// Preset name to create or overwrite.
        name: String,
        /// JSON object payload for the preset patch.
        #[arg(value_name = "JSON")]
        payload: String,
        #[command(flatten)]
        wait: WaitDaemonArgs,
    },
    /// Delete a preset by name.
    DeletePreset {
        /// Name of the preset to operate on.
        name: String,
        #[command(flatten)]
        wait: WaitDaemonArgs,
    },
    /// List available color schemes.
    ListSchemes,
    /// List wallpapers and cached preview paths.
    ListWallpapers {
        /// Print machine-readable JSON instead of human-readable text.
        #[arg(long)]
        json: bool,
        /// Directory to scan for wallpaper files. Defaults to the wallpaper catalog.
        #[arg(long, value_name = "DIR")]
        directory: Option<String>,
    },
    /// List installed cursor themes and preview PNG paths.
    ListCursors(JsonOutputArgs),
    /// List installed icon themes and sample icon paths.
    ListIcons(JsonOutputArgs),
    /// List available presets.
    ListPresets,
    /// Materialize per-scheme terminal files and print shell overrides.
    Env {
        /// Color scheme name (stem in styling/colors/).
        scheme: String,
    },
    /// Show the current theme state.
    Status(JsonOutputArgs),
    /// Print the current state in `styling/state.json` seed format.
    Export,
}

/// Shared by daemon-routed write subcommands racing the daemon's own startup.
#[derive(Debug, Args)]
pub(crate) struct WaitDaemonArgs {
    /// Retry connecting to the daemon for up to this many seconds.
    #[arg(long, value_name = "SECS", default_value_t = 0)]
    pub(crate) wait_daemon: u64,
}

#[derive(Debug, Args)]
pub(crate) struct JsonOutputArgs {
    /// Print machine-readable JSON instead of human-readable text.
    #[arg(long)]
    pub(crate) json: bool,
}

#[derive(Debug, Subcommand)]
enum BrightnessCommand {
    /// Print the currently selected brightness device and value.
    Status(JsonOutputArgs),
    /// Set brightness to an absolute perceived percent.
    Set {
        /// Brightness percent, clamped to 0-100.
        percent: u16,
        /// Override the auto-detected device. Use a backlight name, `ddc`, or `ddc:<i2c-bus>`.
        #[arg(long, value_name = "DEVICE")]
        device: Option<String>,
    },
    /// Increase brightness by one perceptual 5% step.
    Up {
        #[arg(long, value_name = "DEVICE")]
        device: Option<String>,
    },
    /// Decrease brightness by one perceptual 5% step.
    Down {
        #[arg(long, value_name = "DEVICE")]
        device: Option<String>,
    },
    /// Gradually dim the screen for idle handling.
    Dim {
        #[arg(long, value_name = "DEVICE")]
        device: Option<String>,
    },
    /// Restore the previously saved brightness level.
    Restore {
        #[arg(long, value_name = "DEVICE")]
        device: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
enum HyprCommand {
    /// Run a command as a child of Hyprland, argument for argument.
    Exec {
        #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
        command: Vec<String>,
    },
    /// Toggle floating and recenter when promoting a tiled window.
    ToggleFloat,
    /// Apply the laptop lid-switch monitor policy.
    LidSwitch {
        /// Lid state to apply: open, closed, or sync.
        #[arg(value_enum)]
        state: hypr::LidSwitchState,
        /// Internal display connector to disable/re-enable.
        #[arg(long, default_value = "eDP-1", value_name = "MONITOR")]
        internal: String,
        /// Hyprland monitor spec used when the lid opens.
        #[arg(long, default_value = "preferred,auto,1", value_name = "SPEC")]
        open_spec: String,
    },
    /// Focus the numbered workspace set when its pins target an absent monitor.
    ReclaimWorkspaces,
    /// Inspect and update managed Hyprland input settings.
    #[command(subcommand)]
    Input(HyprInputCommand),
    /// Inspect and update the display topology: primary output and arrangement.
    #[command(subcommand)]
    Monitors(HyprMonitorsCommand),
}

#[derive(Debug, Subcommand)]
enum HyprInputCommand {
    /// Show the effective managed Hyprland input settings.
    Status(JsonOutputArgs),
    /// Persist and apply one managed Hyprland input setting.
    Set {
        /// Managed Hyprland input setting to update.
        key: String,
        /// New value for the provided setting.
        #[arg(allow_hyphen_values = true)]
        value: String,
    },
}

#[derive(Debug, Subcommand)]
enum HyprMonitorsCommand {
    /// Show the stored topology and the output the primary resolves to.
    Status(JsonOutputArgs),
    /// Choose the primary output; an empty selector restores automatic choice.
    Primary {
        /// Monitor selector (`desc:<description>` or a connector name), or empty
        /// to let the largest external display win.
        #[arg(default_value = "")]
        selector: String,
    },
    /// Persist a layout already applied to the session, as complete per-output
    /// specs. A spec that omits a field resets that field on the next reload.
    Layout {
        /// JSON payload describing the overrides.
        #[arg(value_name = "JSON")]
        payload: String,
    },
}

#[derive(Debug, Subcommand)]
enum NightLightCommand {
    /// Show daemon-controlled night-light status.
    Status(JsonOutputArgs),
    /// Force night light on until reset to auto.
    On(NightLightTempArgs),
    /// Force night light off until reset to auto.
    Off(NightLightTempArgs),
    /// Hand control back to the solar schedule.
    Auto(NightLightTempArgs),
    /// Switch between on and off based on the current hyprsunset state.
    Toggle,
}

#[derive(Debug, Args)]
struct NightLightTempArgs {
    /// Override the target temperature in Kelvin.
    #[arg(long, value_name = "K")]
    temp: Option<i32>,
}

#[derive(Debug, Subcommand)]
enum SessionCommand {
    /// Show the restore mode and how many windows are waiting to be restored.
    Status(JsonOutputArgs),
    /// Choose whether the previous session's windows come back at login.
    Automatic {
        #[arg(action = clap::ArgAction::Set)]
        enabled: bool,
    },
    /// Reopen the previous session's windows on their workspaces.
    Restore {
        /// Do nothing unless restoring at login is enabled.
        #[arg(long)]
        if_automatic: bool,
        #[command(flatten)]
        wait: WaitDaemonArgs,
    },
}

#[derive(Debug, Subcommand)]
enum DaemonCommand {
    /// Show daemon PID, uptime, subsystem health, and subscriber count.
    Status(JsonOutputArgs),
    /// Subscribe to daemon events and print JSON lines until interrupted.
    Events { topics: Vec<String> },
}

#[derive(Debug, Subcommand)]
enum SunCommand {
    /// Print sunrise/sunset times, the current state, and next events.
    Status(JsonOutputArgs),
}

#[derive(Debug, Subcommand)]
enum AirDropCommand {
    /// Show visibility, incoming requests and the current share.
    Status(JsonOutputArgs),
    /// Be visible to everyone nearby for ten minutes, or stop.
    Visible {
        #[arg(action = clap::ArgAction::Set)]
        enabled: bool,
    },
    /// Accept or decline an incoming request.
    Answer {
        id: u64,
        #[arg(action = clap::ArgAction::Set)]
        accept: bool,
    },
    /// Offer files, links with --url, or text with --text to receivers nearby.
    /// Text that is one link goes as that link.
    Share {
        paths: Vec<PathBuf>,
        #[arg(long)]
        url: Vec<String>,
        #[arg(long)]
        text: Option<String>,
    },
    /// The browser extension's native messaging host: one `{text}` or `{url}`
    /// in, one reply out.
    #[command(hide = true)]
    NativeHost {
        /// The caller's origin and window, which Chromium always passes.
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        caller: Vec<String>,
    },
    /// Send the current share to one of its receivers.
    Send { receiver: String },
    /// End the current share.
    Cancel,
}

#[derive(Debug, Subcommand)]
enum AirPodsCommand {
    /// Show the connected pair and the nearest open case.
    Status(JsonOutputArgs),
    /// Set the connected pair's listening mode.
    Noise {
        #[arg(value_enum)]
        mode: airpods::NoiseMode,
    },
    /// Lower media and let voices through when you start speaking.
    Awareness {
        #[arg(action = clap::ArgAction::Set)]
        enabled: bool,
    },
    /// How close an open case must be to raise its card.
    Reach {
        #[arg(value_enum)]
        reach: airpods::Reach,
    },
}

#[derive(Debug, Subcommand)]
enum HeaterCommand {
    /// Start mining on the GPU and every core.
    On,
    /// Stop both miners.
    Off,
}

pub(crate) type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub(crate) fn invalid_input(message: impl Into<String>) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidInput, message.into())
}

pub(crate) fn invalid_data(message: impl Into<String>) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, message.into())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let message = error.to_string();
            if !message.is_empty() {
                eprintln!("{message}");
            }
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    match Cli::parse().command {
        TopLevelCommand::Brightness(command) => run_brightness(command),
        TopLevelCommand::Hypr(command) => run_hypr(command),
        TopLevelCommand::LaunchQuickshell => launch::run(),
        TopLevelCommand::Network(command) => network::run(command),
        TopLevelCommand::NightLight(command) => night_light::run(command),
        TopLevelCommand::Daemon { command } => run_daemon(command),
        TopLevelCommand::Session(command) => session::run(command),
        TopLevelCommand::Theme(command) => theme::run(command),
        TopLevelCommand::Sun(SunCommand::Status(args)) => solar::print_status(args.json),
        TopLevelCommand::Heater(command) => run_heater(command),
        TopLevelCommand::AirDrop(command) => airdrop::run(command),
        TopLevelCommand::AirPods(command) => airpods::run(command),
        TopLevelCommand::Activate { command } => std::process::exit(activation::run(&command)?),
        TopLevelCommand::FnLock => fn_lock::run(),
        TopLevelCommand::Bridge(command) => bridge::run(command),
    }
}

fn run_daemon(command: Option<DaemonCommand>) -> Result<()> {
    match command {
        None => daemon::run(),
        Some(DaemonCommand::Status(args)) => {
            let status: serde_json::Value =
                ipc::send(&ipc::RpcRequest::DaemonStatus, ipc::DEFAULT_TIMEOUT)?;
            if args.json {
                println!("{}", serde_json::to_string(&status)?);
            } else {
                println!("PID:         {}", status["pid"]);
                println!("Uptime:      {}s", status["uptime_secs"]);
                println!("Subscribers: {}", status["subscribers"]);
                if let Some(subsystems) = status["subsystems"].as_object() {
                    println!("Subsystems:");
                    for (name, info) in subsystems {
                        let state = info["state"].as_str().unwrap_or("unknown");
                        let restarts = info["restarts"].as_u64().unwrap_or(0);
                        match info["last_error"].as_str() {
                            Some(err) => {
                                println!("  {name:<22} {state:<8} (restarts={restarts}) — {err}")
                            }
                            None => println!("  {name:<22} {state:<8} (restarts={restarts})"),
                        }
                    }
                }
            }
            Ok(())
        }
        Some(DaemonCommand::Events { topics }) => ipc::stream_events(topics, |line| {
            println!("{line}");
            Ok(true)
        }),
    }
}

// Daemon-routed and hard-failing: a direct write would be a second writer.
fn run_brightness(command: BrightnessCommand) -> Result<()> {
    match command {
        BrightnessCommand::Status(args) => run_brightness_status(args.json),
        BrightnessCommand::Set { device, percent } => {
            ipc::call(&ipc::RpcRequest::BrightnessSet { device, percent })
        }
        BrightnessCommand::Up { device } => ipc::call(&ipc::RpcRequest::BrightnessStep {
            device,
            direction: ipc::StepDirection::Up,
        }),
        BrightnessCommand::Down { device } => ipc::call(&ipc::RpcRequest::BrightnessStep {
            device,
            direction: ipc::StepDirection::Down,
        }),
        BrightnessCommand::Dim { device } => ipc::call(&ipc::RpcRequest::BrightnessDim { device }),
        BrightnessCommand::Restore { device } => {
            ipc::call(&ipc::RpcRequest::BrightnessRestore { device })
        }
    }
}

fn run_brightness_status(json: bool) -> Result<()> {
    match ipc::send::<serde_json::Value>(&ipc::RpcRequest::BrightnessStatus, ipc::DEFAULT_TIMEOUT) {
        Ok(payload) => {
            if json {
                println!("{}", serde_json::to_string(&payload)?);
            } else {
                #[derive(serde::Deserialize)]
                struct Summary {
                    label: String,
                    percent: u64,
                }
                let summary: Summary = serde_json::from_value(payload)?;
                println!("{}: {}%", summary.label, summary.percent);
            }
            Ok(())
        }
        Err(error) if ipc::socket_unavailable(error.as_ref()) => brightness::status(json),
        Err(error) => Err(error),
    }
}

fn run_hypr(command: HyprCommand) -> Result<()> {
    match command {
        HyprCommand::Exec { command } => hypr::exec(&command),
        HyprCommand::ToggleFloat => hypr::toggle_float(),
        HyprCommand::LidSwitch {
            state,
            internal,
            open_spec,
        } => hypr::handle_lid_switch(state, &internal, &open_spec),
        HyprCommand::ReclaimWorkspaces => hypr::reclaim_workspaces(),
        HyprCommand::Input(command) => match command {
            HyprInputCommand::Status(args) => {
                let state = ipc::query_or(
                    &ipc::RpcRequest::HyprInputStatus,
                    hypr::load_effective_input_state,
                )?;
                hypr::print_input_state(&state, args.json)
            }
            HyprInputCommand::Set { key, value } => {
                ipc::call(&ipc::RpcRequest::HyprInputSet { key, value })
            }
        },
        HyprCommand::Monitors(command) => match command {
            HyprMonitorsCommand::Status(args) => {
                let status =
                    ipc::query_or(&ipc::RpcRequest::HyprMonitorsStatus, displays::status)?;
                displays::print_status(&status, args.json)
            }
            HyprMonitorsCommand::Primary { selector } => {
                ipc::call(&ipc::RpcRequest::HyprMonitorsPrimary { selector })
            }
            HyprMonitorsCommand::Layout { payload } => {
                ipc::call(&ipc::RpcRequest::HyprMonitorsLayout {
                    outputs: serde_json::from_str(&payload)?,
                })
            }
        },
    }
}

fn run_heater(command: HeaterCommand) -> Result<()> {
    let verb = match command {
        HeaterCommand::On => "start",
        HeaterCommand::Off => "stop",
    };
    cmd::run(["systemctl", "--user", verb, "heater.target"])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapped_commands_keep_their_own_flags() {
        let cli = Cli::try_parse_from(["desktopctl", "hypr", "exec", "code", "--new-window", "a b"])
            .expect("cli should parse");
        let TopLevelCommand::Hypr(HyprCommand::Exec { command }) = cli.command else {
            panic!("expected hypr exec command");
        };
        assert_eq!(command, ["code", "--new-window", "a b"]);

        let cli = Cli::try_parse_from(["desktopctl", "activate", "sudo", "--version"])
            .expect("cli should parse");
        let TopLevelCommand::Activate { command } = cli.command else {
            panic!("expected activate command");
        };
        assert_eq!(command, ["sudo", "--version"]);
    }

    #[test]
    fn hypr_input_set_accepts_negative_values_without_double_dash() {
        let cli =
            Cli::try_parse_from(["desktopctl", "hypr", "input", "set", "sensitivity", "-0.1"])
                .expect("cli should parse");

        let TopLevelCommand::Hypr(HyprCommand::Input(HyprInputCommand::Set { key, value })) =
            cli.command
        else {
            panic!("expected hypr input set command");
        };
        assert_eq!(key, "sensitivity");
        assert_eq!(value, "-0.1");
    }
}
