# TODO

Open issues and pending validations. Delete entries when resolved.

## Pending validation (needs real hardware / live session)

- [ ] Desktop suspend/resume (`docs/nvidia.md`): validate the
      post-overlay-removal resume stack and, from the "GPU unlock" boot
      entry, confirm `gpu_unlock` logs `unlocked again after resume` with
      BF16 throughput holding (~113 TFLOPS; resume runs through systemd's
      `nvidia-resume` path, not the kernel notifier). Until a real cycle
      passes, keep
      `kernelSuspendNotifier = false`, the `/var/tmp` VRAM path, and the
      sleep-freeze workaround.
- [ ] Desktop boot (`docs/nvidia.md`), after a switch and reboot: the greeter
      comes up on the first try, `/dev/nvidia-uvm` exists, the kernel log says
      `gpu_unlock: unlocked` only from the "GPU unlock" entry, and
      `systemd-analyze critical-chain display-manager.service` no longer
      waits on `systemd-modules-load`.
- [ ] Displays subsystem, multi-monitor half (needs an external display
      attached): plug and unplug one and confirm the wallpaper lands on it,
      the bar and every surface move to it, and workspaces 1-9 follow — then
      that unplugging hands all three back to the built-in panel. Toggle
      "Main display" onto the internal panel with an external attached and
      confirm that choice survives a relogin, and that a *different* unknown
      monitor still auto-selects. Drag a display in the arrangement canvas and
      check the edge snap and the countdown's revert with two outputs.
- [ ] Laptop power-saver on battery (`docs/laptop-power.md`): compare idle
      package power and battery draw against the old `e-core-only` (before
      56c2f99); if lavd loses clearly, that is the case for bringing it back.
      `power_samples` in `desktopctl.db` records both, tagged by profile.
- [ ] Desktop heater: after a switch, toggle Heater mode from the Power pane
      and confirm Quickshell menus stay responsive while both miners run.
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
- [ ] AirDrop (`docs/airdrop.md`): with Wi-Fi connected on the desktop and
      XPS, confirm `owly doctor` says `concurrent`, transfer a file each way
      with an iPhone and check Wi-Fi stays up through Everyone's 10-minute
      timeout. If the AX200 passes, mark it tested and drop the desktop's
      `allow_untested` and station pin. Also check "Show in Files",
      photo thumbnails (desktopctl logs unrecognized formats), the Nautilus
      and Super+Shift+A share entry points, and sending text and links.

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

- [ ] Find all implicit invariants across the repo and formally prove them or
      produce counterexamples.
