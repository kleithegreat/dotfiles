# Laptop power

## Intent

- power-profiles-daemon's active profile is the only power switch; everything
  profile-dependent *follows* it (`scx_lavd --autopower`, the
  `power-profile-follower` unit, desktopctl for Hyprland's blur and
  animations), so any client, restart or boot restore lands in the same state.
- The charger picks the profile: power-saver on battery, performance on mains.
  Only a change of source does, so a profile picked by hand lasts until the
  next plug, unplug or boot.
- power-saver leaves the panel's refresh rate alone. The display pane would
  save a temporary rate as the chosen one, and unless the panel switches
  seamlessly (unknown) every plug and unplug would black it out for a second.
- power-saver is the only efficiency mode; packing work onto E-cores is the
  scheduler's job, not CPU offlining.
- power-saver caps sustained package power (PL1) instead of disabling turbo.
  Performance has no cap to lift; its headroom is the fan profile.
- The EC owns the fans. Nothing may set `dell-smm-hwmon`'s `pwm*_enable` to
  manual (`1`): the firmware alone reads every sensor it shuts down on, and
  `pwm1_enable=2` returns `EINVAL` on the 9520, so only a power cycle undoes
  it. Fan aggressiveness is requested through `platform_profile`.
- A power sample covers an interval spent wholly on battery and awake, so no
  average mixes in charging or suspend. It joins battery draw with focus time
  ([[desktopctl]]), so watts and minutes per app share one key.

## Quirks

### 400 MHz on the charger is the EC, not PL1
The 65 W USB-C adapter (the 9520 is rated for 130 W) runs at 15 V × 3.25 A,
about 49 W, though it offers 20 V; load drains the battery even while plugged
in. Below about 20% the EC asserts BD PROCHOT and every core holds 400 MHz
under load, in any profile, with the RAPL limits untouched, nothing in the
kernel log, and total draw under the adapter's limit. The charger IC's input
current limit, not PROCHOT, keeps the adapter within its contract; clearing
PROCHOT (MSR `0x1FC` bit 0) only lets load drain a nearly empty battery.

### psys is not battery draw
RAPL `psys` reads about 1.5 W under `current_now` × `voltage_now` at
17–21 W. Use it for fine-grained deltas; quote battery draw from the battery.

### A userspace fan curve powers the machine off with no log at all
Nine thermal zones (`SKIN`, `SEN1`–`SEN8`) have critical trips as low as 63 °C,
bind no cooling device, and the kernel powers off instantly at critical. The
journal just stops. If a rebuild dies silently under load, check
`pwm1_enable` before the battery or charger.

### PCIe ASPM policy parameters are silently ignored
The FADT declares ASPM unsupported, so `pcie_aspm.policy=` boots clean and
does nothing (only the boot log says so). Overriding needs `pcie_aspm=force`.
It reaches only the two SSD links behind Intel VMD. The package first got past
C3 on the boot that added it, but nothing else about that boot was held equal.

### A freeze that logs nothing may be the root SSD dropping off the bus
The SN770 has reports elsewhere of vanishing until a hard reboot, and the
journal vanishes with it. Boot with `pcie_aspm=off` (`e` in GRUB) before
blaming anything else.

### Helium at 30 fps in power-saver is Chromium, not the compositor
Its battery saver follows the portal's `power-saver-enabled` on its own.

### powertop's auto-tune undoes declared settings
`powerManagement.powertop` looks like free savings, but on every boot
`--auto-tune` turns off `sched_autogroup`, turns Wi-Fi power saving back on
against NetworkManager, and rewrites the dirty-page limits. What it was worth
keeping for is declared in `hosts/laptop/system.nix` instead.
