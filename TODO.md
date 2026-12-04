# TODO

Open issues and pending validations. Delete entries when resolved.

## Pending validation (needs real hardware / live session)

- [ ] Fn lock on the laptop: the bar shows a keyboard while media keys are
      on, from login onward, and none in function-keys mode or on the desktop.
- [ ] Session restore on demand: turn "Restore windows at login" off,
      reboot, and confirm nothing reopens and the power menu offers "Restore
      Windows" once.
- [ ] Session restore after closing things: close a terminal and a Helium
      window, then Shut Down within a few seconds; neither comes back. Same
      for logging out with Super+M, which sends no shutdown announcement.
- [ ] Quickshell, what a screenshot could not prove: no OSD while dragging
      the volume slider or right after letting go (it now ignores the shell's
      own volume writes for 400 ms); night-light commit-on-release; Wi-Fi join forms
      including enterprise; Display staged apply and its revert countdown;
      tray menus.
- [ ] Quickshell drawers (`docs/quickshell.md`), what the nested rig could
      not prove: a click outside any drawer, and on another monitor, still
      dismisses it; typing works in Settings' fields (the overlay takes the
      keyboard `OnDemand` now); opening over a fullscreen window shows the
      bar and drawer, and closing drops them back under it with no flicker
      from the Top/Overlay layer swap; a tray icon's menu morphs out of the
      tray drawer; hovering the bar while nothing is open never blocks clicks
      on windows just below it.
- [ ] Desktop Quickshell on Vulkan (`docs/quickshell.md`): after switching,
      confirm `QSG_INFO=1 quickshell` reports the threaded Vulkan render loop
      at 144 Hz and that `Plate`, `RectangularShadow`, and `Settings` render
      cleanly.
- [ ] Laptop Bluetooth: turn the adapter on from the Control Center tile,
      pair something in Settings → Bluetooth, and confirm audio routes to it.
      The shell's native adapter path has never run against a real bluez.
- [ ] Desktop suspend/resume: validate the post-overlay-removal resume stack
      (see `docs/nvidia.md`). Until a real cycle passes, keep
      `kernelSuspendNotifier = false`, the `/var/tmp` VRAM path, and the
      sleep-freeze workaround.
- [ ] gpu-unlock on the desktop (`docs/nvidia.md`): after a reboot the
      kernel log shows `gpu_unlock: unlocked` and a BF16 matmul roughly
      doubles (~65 → ~113 TFLOPS on a 3080); after a suspend cycle it shows
      `unlocked again after resume` and the rate holds. Resume runs through
      the systemd nvidia-resume path, not the kernel notifier gpu-unlock's
      ordering comment assumes.
- [ ] Displays subsystem, multi-monitor half (needs an external display
      attached): plug and unplug one and confirm the wallpaper lands on it,
      the bar and every surface move to it, and workspaces 1-9 follow — then
      that unplugging hands all three back to the built-in panel. Toggle
      "Main display" onto the internal panel with an external attached and
      confirm that choice survives a relogin, and that a *different* unknown
      monitor still auto-selects. Drag a display in the arrangement canvas and
      check the edge snap and the countdown's revert with two outputs.

- [ ] macOS VM on the desktop host, after the move to upstream's
      `apple-gfx-pci` and its option ROM (`docs/macos-vm.md`): boot a guest to
      a rendered desktop on the device, then the Tahoe install, then
      `--console`.
- [ ] Laptop power-saver on battery (`docs/laptop-power.md`): compare idle
      package power and battery draw against the old `e-core-only` (before
      56c2f99); if lavd loses clearly, that is the case for bringing it back.
      `power_samples` in `desktopctl.db` records both, tagged by profile.

- [ ] Theming after the move to KDE's platform theme (`docs/theming.md`):
      with Dolphin and Nautilus open, switch scheme; Dolphin recolors in
      place, Nautilus after a relaunch, and the polkit prompt matches without
      a restart. Toggling dark changes Helium only; Dolphin and Nautilus keep
      the scheme.
- [ ] Union as the Qt style (`docs/theming.md`), after a relogin: popup menus
      and combo boxes get their shadow and rounded corners on Hyprland, the
      polkit prompt and file chooser match, and changing rounding in Settings
      reaches Dolphin on relaunch. The patches in `patches/union` are
      upstreamable; drop each as its fix lands.

- [ ] Desktop heater: after a switch, toggle Heater mode from the Power pane
      and confirm Quickshell menus stay responsive while both miners run.

- [ ] Claude Code restore (`docs/session-restore.md`): after a relogin, each
      terminal that was running `claude` reopens on its workspace inside
      that session, a session that ran `/clear` comes back as the cleared
      one, and quitting the resumed Claude leaves a zsh in the same cwd.
- [ ] AirPods (`docs/airpods.md`), after a reboot with Bluetooth turned on
      only after login: bluetoothd's journal has no `Failed to Add Adv
      Patterns Monitor`. An unpaired case raises Connect when
      opened, the setup-button step pairs and connects it, and closing the lid
      dismisses the card. A paired case raises its charge, only when next to the
      laptop by default (`Reach::floor` in `airpods.rs` is a guess: in a
      café, nobody else's case should raise it).
      Paired from the card, they stay paired through a disconnect and a
      reboot (`bluetoothctl info` says `Bonded: yes`).
      Connected: noise mode and conversation awareness change from the
      Control Center and Settings and follow the stem, the three batteries
      match iOS, and taking a pod out pauses playback while putting it back
      resumes it.
- [ ] AirDrop (`docs/airdrop.md`) with an iPhone. Repeat a file transfer
      each way on the XPS in concurrent mode and check that Wi-Fi stays up
      until Everyone turns off after 10 minutes. Also check "Show in Files",
      photo thumbnails (desktopctl logs unrecognized formats), the Nautilus
      and Super+Shift+A share entry points, and sending text and links.
- [ ] Under nftables: Tailscale, a podman container's network, and libvirt's
      default network all work.
- [ ] Laptop panel power cycles (`docs/hyprland.md`): the boot greeter's
      stall fell from ~2s to 0.88s with the kernel patch. Still to confirm: a
      logout and login log no `PPS 0 turn panel power off` under
      `drm.debug=0x4`.
- [ ] Desktop: `id -u kevin` must print 1000 before its first rebuild with
      the uid pinned in `system/users.nix`.
- [ ] Desktop: with `tcp_bbr`/`sch_fq` preloaded (`system/configuration.nix`),
      `systemd-sysctl.service` takes well under 0.1s (the laptop passes).
- [ ] Laptop boot after the uvm softdep patch and initrd trim
      (`docs/nvidia.md`): `systemd-modules-load` no longer waits on NVIDIA,
      `lsmod` shows `nvidia_uvm`, a CUDA app runs, and login reaches Hyprland
      (`AQ_DRM_DEVICES` needs `/dev/dri/nvidia-gpu` by then).

## Open issues

- [ ] Hyprland (low): the Bitwarden popup rule matches
      `chrome-nngceckbapebfimnlniiiahkandclblb-Default`; check with
      `hyprctl clients` that Helium really gives the popup that class.
- [ ] Spotify does not follow the desktopctl scheme. spicetify-nix bakes
      `color.ini` into the store at build time, so the old `spicetify`
      target (runtime `spicetify update` against a mutable install) cannot
      come back as it was; it is in git history.

## Queued challenges

From [delusional prompts session](conversation://db32bda4-9432-421f-a6ce-54a77791b9f0)
(prompt: *"your prompts should feel a little delusional: make this 100x faster / delete half the codebase without breaking anything / turn every bug we've ever fixed into a property test / find all implicit invariants, formally prove them or find counterexamples"*):

- [ ] Turn every bug fixed in git history into a property test (Rust
      `proptest`, Python property tests, etc.).
- [ ] Find all implicit invariants across the repo and formally prove them or
      produce counterexamples.
- [ ] Profile and make hot paths drastically faster (`desktopctl`, Nix eval,
      `pkgs/ctx`, Quickshell).
