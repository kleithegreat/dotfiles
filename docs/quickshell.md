# Quickshell

## Intent

- The design system is structural. `Theme` maps the scheme onto roles and
  hands them out unmodified — the theming pipeline already guarantees the
  ramp ([[theming]]); only interaction states are computed, as alpha over the
  foreground. `Metrics` holds space, radius and size scales, `Motion`
  durations and curves. A one-widget constant lives at that widget, or
  nowhere. Widgets never reach for palette slots.
- Panels are opaque. Only the bar, its drawers and the modal scrim are
  translucent, and their alphas stay above `ignore_alpha` in
  `config/hypr/rules.lua` or they lose blur. Drawers take no scrim.
- At most one managed surface is open: one name in `ShellState`. The overlay
  window draws the bar, the drawers and the modal, and never unmaps: mapping a
  full-screen layer per open was the shell's worst hitch. It owns focus,
  outside-click dismissal and the scrim; closed, its mask is the bar alone.
- Motion is QML's alone: `quickshell:*` layers are `no_anim` in
  `config/hypr/rules.lua`. Hyprland's unconfigured `layers` animation
  inherits `global` (~800 ms) and stacks on every map and unmap, which reads
  as the whole shell lagging.
- Bar surfaces are drawers: one outline with the bar (`Plate`), grown out of
  the control that summoned them, morphing into the next drawer rather than
  closing and reopening, and shrinking back into the control. Bar items
  publish their origin (`ShellState.setOrigin`), so a keybind-opened drawer
  grows from its button too. Drawers move by geometry, never by scale, so
  text stays crisp without layering.
- Geometry that can be retargeted mid-flight runs on `Ui.Spring`: velocity
  carries over, where a curve restarts from rest and visibly stalls.
- The shell lives on exactly one output, chosen by the daemon
  ([[desktopctl]]), and every window names it; an unnamed window defaults to
  `screens[0]`.
- Services own state and expose values; presentation composes text. One
  capability, one write path. A control the host cannot support is absent,
  not disabled.
- QML never edits config files. Every mutation is a `desktopctl` call on one
  serialised queue, staged optimistically and rolled back on real completion;
  failures surface as toasts. All `hyprctl` goes through `Compositor`
  ([[hyprland]]: failures exit 0).
- State arrives over `Desktopctl`'s subscription, never by polling.
  Reconnecting is load-bearing: daemon and shell start concurrently and
  restart independently. A one-shot status read is the degraded path.
- Keybinds reach the shell as Hyprland global shortcuts named after the
  surface they toggle (`quickshell:<surface>`), never through a process per
  keypress: a `qs ipc` client costs ~200 ms before anything moves. The names
  are shared with `config/hypr/keybinds.lua`, which only changes on rebuild.
- Pointer-first: no keyboard contract beyond Escape closing the surface.
- Monitor-button brightness changes are not watched; do not add a poll.

## Quirks

### A `Socket` whose connect failed is dead for good
Setting `connected` again is a no-op while the failed socket exists, so
`Desktopctl` recreates the Socket per attempt. A local socket connects
synchronously inside the assignment, before the handler is wired, so the
subscribe is written from `ready`.

### A `var` array model resets its Repeater and kills in-flight drags
A reassigned array can't be diffed; every delegate is recreated, taking the
pointer grab with it. Views over arrays rebuilt on write key the model on the
*count* and index into the array.

### Wheel scrolling bypasses Flickable's bounds
`Scroll` animates `contentY` from a `WheelHandler`; the rubber band is
`Metrics.resist`, released by a timer.

### Draggable controls inside a `Scroll` need `claimsDrag`
Otherwise Flickable steals the grab and sliders become click-to-set. Buttons
must not claim it: dragging across one is a legitimate scroll.

### Risky display changes are staged and batch-applied, never live
One `hyprctl eval` chunk covering every output, then a countdown that reverts
unless kept. Per-control writes can strand the session on an unviewable
layout. Applying scrolls to the confirm card: a countdown nobody sees always
reverts, which reads as Keep being broken. The main-display toggle cannot
blind you, so it skips the flow.

### Bar lifetime follows Hyprland's monitor list, not `Quickshell.screens`
Qt keeps placeholder `QScreen`s through output churn.

### A window's visibility must be one property nothing else can drive false
`visible: open || linger.running` with the linger restarted from a handler
unmaps one pass before the handler runs, then remaps with animation — the
panel pops back after dismissal (`closelayer`/`openlayer` on the event socket).

### A Behavior starts before bindings on the flag that moved its property
`duration: shown ? a : b` inside a `Behavior` still reads the old `shown`, so
every entrance played the exit's timing and every exit the entrance's; it
looked like choppy motion, not like a swap. Direction-dependent animations go
through `Ui.Reveal`, which decides from its own `targetValue`.

### Turning a mapped surface `Exclusive` drops the focus grab
The overlay stays mapped, so its keyboard focus flips as a surface opens.
Flipping it to `Exclusive` while `HyprlandFocusGrab` activates makes Hyprland
clear the grab at once: every surface closes the instant it opens. `OnDemand`
keeps the grab, and the grab hands the surface the keyboard, so Escape works.

### A geometry animation on a window that unmaps replays when it maps
A `Behavior` queued while hidden runs in full on map, so hints slid across the
screen. Geometry is placed while hidden and animated only while shown; those
`enabled:` guards are load-bearing, and the clamp uses the screen's width.

### A missing binary never emits `exited`
State a probe would set defaults to "absent", and probes never chain on
another's exit code — the chain stalls silently at the first missing binary.

### Battery sysfs reports a charge interval even when the cap is off
The thresholds show the stored interval in any mode; only
`smbios-battery-ctl --get-charging-cfg` says whether the cap is engaged.

### Singletons are constructed on first reference
`shell.qml` touches polling/subscribing services in `Component.onCompleted`;
that block is load-bearing.

### A missing tray icon loads *successfully* as a magenta checkerboard
`Image.status` is `Ready` for the placeholder; test names with
`Quickshell.iconPath(name, true)` first and fall back to a monogram.

### `Repeater.itemAt` in a binding never re-evaluates
It reads as null while the delegates are being created and nothing notifies
once they exist, not even through a `count` dependency. A delegate that must
be found tells its finder itself (`Segmented`'s pill, `Settings`'s sidebar
highlight).

### Mapping functions in bindings never re-evaluate
A binding on `mapToItem`/`mapToGlobal` captures zero; bar items expose
`anchorPoint()` for callers to ask at click time.

### Reload sees neither new files nor Loader-URL panes
A new file is not in the generated qmldir until a restart (`nrs` restarts the
shell when its files moved). Settings panes are reached through
`Loader.source`, so their edits also need a restart.

### A Hyprland snapshot can be older than the events already handled
Quickshell used to prune workspaces missing from its startup `j/workspaces`
reply, so a window session restore opened meanwhile lost its workspace for
good, and visiting it brought back an empty one. It looks like a bar bug, but a
fresh `quickshell` instance reads the same workspaces correctly. The patch in
`patches/quickshell/` leaves removal to `destroyworkspacev2`;
`quickshell log --rules 'quickshell.hyprland.*=true'` shows the order.

### Hundreds of bogus lint warnings mean stale or missing qmldirs
Quickshell synthesizes them only in memory, so `nix develop` generates
gitignored ones for qmlls and qmllint; rerun it after adding a component.
Never commit them: a real qmldir turns the synthesis off for its directory.
qmllint also reports every singleton as undeclared when given a relative path.

### `Quickshell.Services.SystemTray` shadows the bar's `Status`
It exports a `Status` enum, so `bar/Status.qml` becomes "Element is not
creatable" in any file importing it. The tray button keeps that import in
`bar/Tray.qml`.

### A sibling type resolves only in a directory imported as a module
`ui/` files use siblings bare because `qs.ui` is imported elsewhere.
`surfaces/settings/` is never imported, so a component added there fails with
"X is not a type" even after a restart. Shared components go in `ui/`.

### A polkit prompt raised from a shell surface cannot be answered
The dialog opens under the layer surface and the action hangs. Every
privileged call needs a polkit rule in the host module in the same change —
`fprintd-delete` needs `setusername` as well as `enroll`.

### Tray menus are drawn here
`QsMenuAnchor.open()` needs `UseQApplication` and opens a Qt widget
menu; `TrayMenu` renders the model through `QsMenuOpener` instead.

### `ping` reports its summary on SIGINT, not SIGKILL
The bufferbloat ping must be stopped with `kill -INT`.

### A layer surface's own buffer clips its shadow
Windows holding a floating `Surface` reserve `Surface.shadowPad` and pull their
margin back by it; `Metrics.shadowReach` derives from `elevation`. The padding needs a `mask` or it eats
desktop clicks.

### `layer.enabled` on a `Surface` clips its shadow
The layer renders at the item's size, so the shadow vanishes for the whole
entrance animation. `Surface.flatten` layers the content instead;
`layer.sourceRect` darkens the panel rather than fixing it.

### Drawer content declares its own height
Deriving it from the holder is a binding loop QML resolves to zero height.

### `SpringAnimation` steps in fixed 16 ms ticks
`ui/Spring.qml` implements a closed-form damped spring on `FrameAnimation`
instead of Qt's `SpringAnimation`, because `QSpringAnimation` quantizes time by
`elapsed / 16` (~62.5 Hz stutter on 120/144 Hz panels).
