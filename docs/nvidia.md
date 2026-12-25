# NVIDIA

## Intent

- The laptop is Intel-primary with PRIME offload; the desktop is dedicated
  NVIDIA. GPU policy (`hardware.nvidia.*`, `videoDrivers`,
  `__EGL_VENDOR_LIBRARY_FILENAMES`) is host-local; the shared baseline never
  sets an EGL vendor policy. Home Manager's only GPU role is picking the host
  `env.lua`.
- `cudaCapabilities` is the one shared GPU setting, because both hosts are
  sm_86. CUDA is unfree and built locally, and at the default nine
  architectures libnvshmem (a comfyui → torch dependency) OOMs the laptop. A
  non-sm_86 GPU means growing the pin or moving it into hosts.
- The laptop runs `nvidia-powerd` (Dynamic Boost) only in the performance
  profile: others report that it keeps the dGPU from powering off.
- Desktop suspend workarounds stay until a real resume cycle passes
  (`TODO.md`).
- The desktop can run gpu-unlock to lift GeForce's half-rate FP16/BF16/TF32
  tensor cap, but only when booted from its own "GPU unlock" GRUB entry; the
  default entry leaves the card stock. Not the laptop: finegrained power
  management powers the dGPU off at idle, which silently drops the unlock.
  gpu-unlock's NVIDIA 610 pin only feeds its own firmware extraction and is
  independent of the driver that runs; never bump one to match the other.

## Quirks

### The resume failure has a specific signature
A ~31s stall between `PM: suspend exit` and display recovery with
`NVRM: _kgspRpcRecvPoll: GSP RM heartbeat timed out` in the journal. Compare
against that before calling a cycle passed. Garbled resumes mean the
`/var/tmp` VRAM path is gone; a black screen means the sleep-freeze override is.

### `AQ_DRM_DEVICES` cannot use `/dev/dri/by-path` symlinks
It is colon-separated and by-path names contain colons; Hyprland finds no GPU
and SDDM bounces back to the greeter. Laptop udev rules create colon-free
`intel-gpu`/`nvidia-gpu` links, matched on the PCI parent's *driver* (the dGPU
sits under an Intel root port) and `DEVTYPE=drm_minor`. A driver swap or rule
typo kills login: boot the previous generation, or debug from a TTY with
`udevadm info --attribute-walk --name=/dev/dri/cardN`.

### nixpkgs' `softdep nvidia post: nvidia-uvm` never fires for the open module
The open `nvidia.ko` declares its own `MODULE_SOFTDEP("pre: ...")` for LKCA crypto modules,
depmod writes it to `modules.softdep`, and libkmod honours only the first
softdep line per module, so no modprobe.d line can add to it (nixpkgs#334180;
kmod's own test for this is expected-fail). nixpkgs works around it by
eager-loading `nvidia_uvm`, which held `sysinit.target` while the GSP booted
(~1.9s on the laptop, ~3.2s on the desktop). Both hosts instead patch the post
dep into the module and filter the eager entry out of
`modules-load.d/nixos.conf`; delete both once nixpkgs fixes this upstream. `modprobe --show-depends nvidia` must list
`nvidia-uvm.ko`; CUDA failing with no `/dev/nvidia-uvm` means the patch was lost.

The desktop also patches `pre: gpu_unlock` into the same declaration, for the same
reason: gpu_unlock must finish before nvidia binds the card, and listing it in
`boot.kernelModules` races udev's coldplug. Lost ordering fails quietly: the
card runs at half rate and the kernel log says `gpu_unlock: unlock failed (-16)`.
`modprobe --show-depends nvidia` must list `gpu_unlock.ko` before `nvidia.ko`.

### `gpu_unlock` in `lsmod` does not mean the card is unlocked
The default entry loads it too, where it does nothing without
`gpu_unlock.targets`. Moving the firmware into the specialisation looks
cleaner but breaks resume: gpu_unlock rereads it after every suspend, and
`nrs` activates the default system even when the unlock entry is booted.

### The desktop's greeter must wait for the NVIDIA card
simpledrm holds `card0` from the first second until the driver loads, so a
greeter started early runs on a device that then disappears. The eager
`nvidia_uvm` used to hide this by holding all of boot. `display-manager` now
orders after `dev-dri-nvidia\x2dgpu.device`, which only the driver's own card
creates; if the driver never loads, the greeter appears after a 90s timeout.

### The Mesa-only EGL policy does not cover Vulkan
The Vulkan loader still opens NVIDIA's ICD, so GTK4 woke the suspended dGPU
(~1.4s) on every launch; `GSK_RENDERER=gl` prevents it. Check
`/sys/bus/pci/devices/0000:01:00.0/power/runtime_status` around a launch.
