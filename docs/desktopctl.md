# desktopctl

## Intent

- One Rust binary owns the desktop glue; its daemon is the single writer of
  all mutable desktop state (theme, hypr override files, brightness, night
  light, the window session). CLI write subcommands are socket clients that
  hard-fail when the daemon is unreachable — never a second writer.
- Exceptions: `theme sync` runs in-process because Home Manager activation has
  no session; `theme env` runs in-process because SSH logins may lack a
  graphical session and writes only per-scheme cache/slug files, never host
  state; `toggle-float`, `lid-switch`, `reclaim-workspaces`, `hypr exec`,
  `activate` and `heater` persist nothing and must work with the session locked
  or the daemon dead; `network` changes only NetworkManager's state.
  Status reads prefer the daemon but fall back to direct reads.
- Subscribers get a snapshot per topic, then change events after each commit.
  A snapshot may span events (brightness sends DDC devices after enumeration,
  so the slider never waits a second to exist), so subscribers merge by device.
- Versioned theming data resolves from `DESKTOPCTL_DATA`, the package's own
  store copy, so a `git checkout` cannot change what a session renders. The
  fallback `~/repos/dotfiles/styling` is the authoring path.
- The daemon is a `graphical-session.target` user service: supervised, ordered
  and journaled. Auxiliary subsystems fail alone; only the socket server
  exiting ends the process.
- The daemon alone decides the primary output, stored as a selector (empty =
  largest external, else the built-in) and published resolved. Quickshell reads
  it rather than deriving it, because it also decides workspace ownership.
- Applying a layout and persisting it are separate: the display pane applies
  through `hyprctl` so its countdown can revert; only a kept layout is written.
  Each output stores its *whole* spec (a file omission resets, see
  [[hyprland]]), and stored outputs merge, so an unplugged display keeps its
  entry.
- Keep new logic in small pure helpers with tests; the subprocess choreography
  around `hyprctl`, `hyprsunset`, `brightnessctl` and `ddcutil` should not grow.
- The daemon's focus tracker is the only writer of focus aggregates into
  `desktopctl.db` (published on `"focus"` as `focus.changed`). Totals exclude
  `__locked__`, `Desktop`, `Quickshell` and empty classes so percentages sum to
  100 while locked time stays in SQLite.
- The SSH UX bridge (`desktopctl-bridge.sock`, mode `0600`) is intentionally
  separate from `desktopctl.sock`: it is forwarded only to trusted SSH hosts
  and exposes only `http(s)://` URL open + loopback port forwarding, Wayland
  clipboard read/write, and remote `cwd` tracking — never host mutations or
  arbitrary local file reads.

## Quirks

### ddcutil: `--bus`, never `--display`; checks only on `detect`
`--display` re-runs full detection per call (~1s vs ~0.1s), so DDC devices are
keyed on the bus from `detect --brief`, re-read every status because buses
move. An empty detect is final; only a failed one falls back to bus-less
probing. Reads and writes pass `--skip-ddc-checks`; `detect` keeps them because
classifying buses is their job. `--noverify` stays off despite `man ddcutil`:
verification failure is what triggers Quickshell's corrective refresh.

### A brightness slider jumping backward is a racing read
Look for a status read or event describing a pre-write world;
`services/Brightness.qml` guards both.

### A busy daemon is not an unreachable one
The fallback covers a *dead* daemon. A `brightness status` colliding with a
subscriber's ~1s DDC snapshot times out with exit 1 and **empty stdout**;
treating that as "no devices" makes a transient permanent, so `Brightness.qml`
keeps its last list on a failed read.

### External monitor brightness needs DDC/CI plus i2c access
DDC/CI on in the monitor OSD, `ddcutil detect` sees it, and the user is in
`i2c` after a rebuild *and fresh login*.

### Workspace rules never move a workspace that already exists
Re-pinning must re-issue the rule *and* `hl.dsp.workspace.move` each one,
through different hyprctl verbs.

### `--wait-daemon` waits for desktopctl's daemon, not awww's
`awww img` exits at once if awww's socket is missing, and even a bound socket
may have no output yet ("none of the requested outputs are valid"). The
wallpaper target waits until `awww query` lists an output; a `sleep` in
autostart is not a substitute.

### Fn+Esc reaches desktopctl only through a kernel patch
dell-wmi receives the press (WMI type `0x0012`, code `0xe035`) and marks it
`KE_IGNORE`, and an ignored sparse-keymap entry cannot be remapped from
userspace. `dell-wmi-report-fn-lock-button.patch` reports it as `KEY_FN_ESC`
(Hyprland `code:473`). The press does not say the mode; the firmware's
`FnLockMode` attribute does (`EnableSecondary` = media keys), and it is
root-only until `fn-lock-readable.service` opens it. Delete the patch once
upstream maps the key.

### The desktop-entry index is built once at daemon startup
An app installed later shows its raw class until a daemon restart (the data is
fine). A wrong label for an installed app means its `StartupWMClass` or file
stem doesn't match the class Hyprland reports.

### Pausing a `zbus` `MessageStream` deadlocks the shared `system_bus`
`SocketReader` broadcasts into a 64-message non-overflowing channel per
`MessageStream` (`DEFAULT_MAX_QUEUED`), so a stream that stops polling during a
debounce sleep or an outgoing D-Bus call blocks `SocketReader` once 64 signals
arrive — including the `MethodReturn` reply that stream is awaiting, freezing
`system_bus` while subsystem health still reads `"running"`. High-volume signal
streams (such as BlueZ discovery) must drain continuously into a `Notify`.

### `wl-copy` hangs `wait_with_output()` unless stdout and stderr are null
`wl-copy` forks a background Wayland clipboard owner that inherits the child's
stdout and stderr file descriptors, so a standard `Command::output()` or
`Stdio::piped()` call blocks until the clipboard is overwritten by another app.
Callers must pass `Stdio::null()` for both `stdout` and `stderr` and `wait()`.

### Remote SSH clipboard runs a data-control server instead of forwarding Wayland
Wayland clipboard transfers pass pipe FDs over `SCM_RIGHTS`, which OpenSSH
streamlocal forwarding drops, and forwarding the compositor socket would break
the bridge's isolation invariant, so `desktopctl-bridge-wayland` serves a
clipboard-only Wayland socket (`ext_data_control_v1` / `zwlr_data_control_v1`)
on the remote host. Alacritty carries
`patches/alacritty/ssh-bridge-drop-and-image-paste.patch` because upstream has
no config hooks for `DroppedFile` or image `Action::Paste`.
