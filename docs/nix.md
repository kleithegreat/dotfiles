# Nix

## Intent

- One flake, one `nixosConfigurations.<host>` per machine. `nixosHost` in
  `flake.nix` is plumbing only (module stack, `host` facts, Home Manager) and
  never hides host policy, hardware or package choice. Modules gate on host
  facts (`host.nativeOptimizations`, `host.name`).
- Layers: `system/` shared privileged policy; `hosts/<name>/` hardware and
  host-only overrides; `home/` user packages and session glue; `config/`
  app config Home Manager deploys on rebuild; `styling/` theming data
  desktopctl deploys on theme apply ([[theming]]) — a file desktopctl merges
  lives in `styling/bases`, never `config/`.
- `xdg.configFile` deploys static files only, never generated theme outputs,
  which must stay writable outside the store. Trees are linked file by file so
  generated siblings can sit beside them.
- GUI apps needing system D-Bus services or polkit actions install through
  NixOS, not `home.packages`, which never registers system helpers
  (partition-manager, bitwarden-desktop).
- Every host runs the stock nixpkgs kernel. A custom boot-critical kernel
  (Clang/LTO/CachyOS, forced initrd lists) already caused an undebuggable
  no-journal boot failure; runtime policy goes in `kernelParams`, sysctls and
  services. Only the laptop carries Kconfig trims, and firmware trims to match:
  hardware it can never have, never what could be plugged in. Each family is its own `kernelPatches`
  entry, so a bad boot bisects by dropping entries; they cost it every
  substitution.
- An override for one consumer is scoped to that consumer, never top-level:
  shadowing a shared dependency in an overlay silently turns unrelated
  nixpkgs consumers (such as whisper-cpp and ffmpeg-full) into
  local builds.
- `pkgs.optimized.<name>` namespaces native builds and never shadows
  `pkgs.<name>`, so nothing that was not opted in loses cache hits. `zstd`,
  `lz4` and texlive stay out: the first two cascade rebuilds through
  libarchive/cmake/llvm and systemd/nix, and optimized texlive turned seven
  substitutions into ~1600 source builds from an unreliable mirror for code
  that is I/O-bound anyway.
- Deliberate, whatever audits say: `mitigations=off`, the laptop's
  `max-jobs = 2`, and the checked-in `initialPassword` (bootstrap login; SSH
  password auth is off).

## Quirks

### Rust `-sys` crates link system libraries, whatever `Cargo.toml` asks
nixpkgs' cargo setup hook (`cargoUseSystemLibs`) exports
`LIBSQLITE3_SYS_USE_PKG_CONFIG`, `AWS_LC_SYS_USE_SYSTEM`, `JEMALLOC_OVERRIDE`
and friends in every `buildRustPackage`, so a `bundled` feature or vendored
build is silently ignored and the failure surfaces as `cannot find -lsqlite3`
or a missing `nixpkgs.XXXX/use/system/library` path. Give the derivation the
library and `pkg-config` (`rust-jemalloc-sys` for tikv-jemalloc-sys). A
`staticlib` hands that library to its consumers through `Libs.private`, so
the Rust build passes and the consumer's link fails; propagate it.

### A stock package compiling locally is usually a Hydra failure at this pin
nixos-unstable advances only on its tested jobs, so it can sit on a commit
whose codex or anki build failed, and the cache never gets those paths. Look
the job up under `hydra.nixos.org/job/nixos/unstable/nixpkgs.<name>.x86_64-linux`;
if a later eval built it, `nix flake lock --override-input nixpkgs
github:NixOS/nixpkgs/<that rev>` keeps `nixos-unstable` in `flake.nix` and the
next plain update moves past it.

### A dirty `moneymachine` or `wallpapers` checkout voids the whole `nix flake update`
Nix refuses to lock a dirty local input, and drops every other input's update
with it, exiting 0 without a word. Update the others by name, and lock the
local one to its last commit with `nix flake lock --override-input moneymachine
"git+file:///home/kevin/repos/moneymachine?rev=<HEAD>"`.

### Laptop Kconfig parent trims need child-symbol unsets
Disabling a parent (Nouveau, Hyper-V DRM, AMD SEV) orphans nixpkgs' mandatory
children and the config builder fails with `unused option`. Pair each trim with
`lib.kernel.unset` for the children; never reach for `ignoreConfigErrors`.
The builder reports them a layer at a time; mapping every option
`common-config.nix` sets to the Kconfig file defining it finds them at once.
The TV media switches are forced on until `MEDIA_SUPPORT_FILTER` is set.

### The Home Manager release-mismatch warning means a stale lock
nixos-unstable is always the next release, so Home Manager tracks `master`,
never a release branch. When unstable bumps its version, `master` follows
within days; until the lock catches up every switch warns. Fix it with
`nix flake update home-manager`; don't disable
`home.enableNixpkgsReleaseCheck`.

### `texlive.combined.scheme-medium` recurses on this pin
It pulls `asymptote` and evaluation blows up, so `home/packages.nix` uses
`scheme-small` plus extras. tlpdb dependencies are incomplete: after adding a
package, compile *every* document that loads it and add what the logs name.

### `pipe-operators` has to be bootstrapped by hand once per machine
The config needs the feature it turns on. Break the loop with
`nrs --option experimental-features "nix-command flakes pipe-operators"`;
`nixos-rebuild` rejects `--extra-experimental-features`, and the flake's
`nixConfig` is ignored until the user is trusted.

### Native builds are fenced by per-host `requiredSystemFeatures`
`-march=native` output depends on the builder CPU, so native derivations
require `native-optimized-<host>`, advertised only while
`host.nativeOptimizations` is on. The switch that first enables it runs through
a daemon that doesn't advertise it yet, hence `nrs` passing `system-features`
to `sudo nixos-rebuild` (a plain user `--option system-features` is refused).

### AppImage apps need shell-parent launchers for Vicinae
Vicinae's detached launch can take an AppImage/FHS wrapper handoff as success
and lose the app, so `pkgs/bambu-studio` points its desktop file at `$out/bin/<app>-desktop`, which runs the binary *without*
`exec`. Bambu stays on the Ubuntu AppImage (the nixpkgs source build is an
untested beta; the Fedora one links removed WebKitGTK 4.0); locale errors on
start mean a stale `language` key in `~/.config/BambuStudio/BambuStudio.conf`.

### Vicinae server has exactly one owner: Hyprland autostart
`services.vicinae` stays disabled; enabling it starts a second, competing
server. The server caches desktop entries across switches, so `nrs` replaces it.

### `nrs` mutes Hyprland's config watcher during activation
Home Manager swaps `~/.config/hypr/` links one at a time and each swap triggers
a reload against momentarily missing files. `desktopctl activate` compares
contents, not links: every generation relinks every file. It restarts no user
units, because Home Manager's sd-switch already restarts the ones that changed.

### Hyprland must follow the system nixpkgs
It dlopens the system Mesa for its GBM allocator; with its own glibc a system
bump broke `libgallium` and Hyprland aborted right after SDDM login, the same
symptom as the `AQ_DRM_DEVICES` quirk in [[nvidia]]. Crash reports in
`~/.cache/hyprland/` tell them apart. No Cachix: the stack is patched and
native-built, so the public cache can never hit.

### Haruna must share the session Qt/KDE package set
The `kde` Qt platform theme is a plugin built for the session's Qt ABI;
Haruna from another nixpkgs aborts at startup.

### Helium is not a normal Chromium package
It dlopens GTK file-chooser libraries that are never `NEEDED`, hence the
hand-built `LD_LIBRARY_PATH`. Its user-data-dir is `~/.config/net.imput.helium/`,
so External Extensions JSON is generated there, not under `helium/`. Helium
also drops `prodversion` from Web Store update checks, and the store answers
`noupdate` without it, so a declared extension silently never installs unless
`external_update_url` carries `prodversion` itself. Already-installed ones keep
working, which hides this.

### ComfyUI packaging traps
- nixpkgs' ComfyUI takes source `torch`, which is CPU-only without
  `cudaSupport` and an uncached hours-long build with it, so `pkgs/comfyui`
  swaps in the `-bin` wheels. First builds still compile NCCL and NVSHMEM for
  a long time, per host.
- Custom nodes can't pip-install into the store; pass nixpkgs' `extraPackages`
  through `upstreamComfyui`.
- A CPU startup check and even `torch.cuda.is_available()` miss Triton's
  host compiler requirement. Run a JIT kernel with an empty `TRITON_CACHE_DIR`:
  the bundled `ptxas` handles GPU code, but the Python driver needs a C compiler
  on `PATH` before the first launch.
- comfy-kitchen's CUTLASS kernels take 1–3 GB per compiler, so at default
  cores the laptop OOMs with a generic "CMake build failed"; the kill is only
  in the kernel log. Build a bump with `--cores 4`.
- Its source needs submodules. A hash from `nix flake prefetch` has none, and
  Nix accepts it from the store, then fails on a missing `cute/tensor.hpp`.

### MGLRU `min_ttl_ms` is the working-set protection
There are no LE9-style `vm.*` knobs to find. Don't lower `vm.swappiness` from
180: swap is zram-only, so swapping is cheaper than dropping page cache.

### Mission Center's "Run Additional Setup" is a dead end
`Error executing /tmp/missioncenter-magpie-setup: No such file` means its
`#!/bin/bash` is missing, not the script — and every line of it is inert on
NixOS anyway. `system/configuration.nix` installs its two effects declaratively.
The powercap rule re-opens `energy_uj`, a known side channel (PLATYPUS,
CVE-2020-8694); weigh that before copying it.

### Magnitude packaging traps
`magnitude` and `magnitude-service` are Bun single-file executables (`dontFixup = true`,
otherwise stripping/patchelf breaks their appended payload) and require
`update-package.json` (`{"format":"docker"}`) so they do not try to self-update
into `/nix/store`. `magnitude-service` clears `LD_LIBRARY_PATH` when spawning
`magnitude-inference`, so `libcuda.so.1` and `runtime/libnvrtc.so.12` reach it only
through the wrapper's `NIX_LD_LIBRARY_PATH` and `nix-ld`; an `LD_LIBRARY_PATH`
prefix looks like it should work and silently does nothing.
`magnitude serve` treats any `~/.config/systemd/user/magnitude.service` as a
unit an older Magnitude generated and tries to retire it; a home-manager symlink
there fails with `Legacy unit must be a bounded regular file owned by this user`,
which reads like a permissions problem but is a name collision.
