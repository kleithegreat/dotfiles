# TODO

Open issues and pending validations. Delete entries when resolved.

## Pending validation (needs real hardware / live session)

- [ ] Desktop suspend/resume (`docs/nvidia.md`): validate the
      post-overlay-removal resume stack and, from the "GPU unlock" boot
      entry (new, so it needs a switch first), confirm `gpu_unlock` logs
      `unlocked` at boot and `unlocked again after resume` with BF16
      throughput holding (~113 TFLOPS; resume runs through systemd's
      `nvidia-resume` path, not the kernel notifier). Until a real cycle
      passes, keep `kernelSuspendNotifier = false`, the `/var/tmp` VRAM path,
      and the sleep-freeze workaround.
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
- [ ] SSD link power saving (`docs/laptop-power.md`): update the SN770's
      firmware (731030WD here; from Windows, Western Digital's dashboard), then run
      from the "SSD link power saving" GRUB entry for a week or two. Success is
      C6 or deeper in `/sys/kernel/debug/pmc_core/package_cstate_show`, lower
      idle draw in `power_samples`, and no freeze: then move
      `pcie_aspm=force` to the default entry. Otherwise drop it. Either way the
      specialisation goes.
- [ ] Dynamic Boost (`docs/nvidia.md`): on battery with nothing on the dGPU,
      `/sys/bus/pci/devices/0000:01:00.0/power/runtime_status` still reads
      `suspended`. If it does on mains in the performance profile too, run
      `nvidia-powerd` always and drop the follower's gate.
- [ ] Desktop heater: toggle Heater mode from the Power pane and confirm
      Quickshell menus stay responsive while both miners run.
- [ ] AirDrop crypto: rustls deprecated its `ring` provider, so desktopctl
      builds with a warning. Moving to `aws_lc_rs` needs a transfer in each
      direction with a real Apple device.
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
- [ ] Joining a WPA-Enterprise network from Settings (`network.rs`): a wrong
      password says so and leaves no saved profile behind, a right one connects.
      Then switch DNS to 1.1.1.1 and back to automatic on that connection.
- [ ] AirDrop (`docs/airdrop.md`): with Wi-Fi connected, confirm `owly doctor`
      says `concurrent` on the XPS (the desktop does), then on both transfer a
      file each way with an iPhone and check Wi-Fi stays up through Everyone's
      10-minute timeout. If the AX200 passes, mark it tested and drop the desktop's
      `allow_untested` and station pin. Also check "Show in Files",
      photo thumbnails (desktopctl logs unrecognized formats), the Nautilus
      and Super+Shift+A share entry points, and sending text and links.

## Waiting on nixpkgs

- [ ] `overlays/nixpkgs-master.nix`: drop `anki` and `solaar` once
      nixos-unstable has NixOS/nixpkgs#607184 and #607160; both only fix builds.
- [ ] `pkgs/comfyui`: drop `cudaWheel` once nixpkgs' `torch-bin` and
      `torchvision-bin` pass its Python metadata check themselves.
