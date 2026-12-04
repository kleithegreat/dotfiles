hl.env("DESKTOPCTL_IDLE_INHIBIT_DEFAULT", "1")
hl.env("LIBVA_DRIVER_NAME", "nvidia")
hl.env("GBM_BACKEND", "nvidia-drm")
hl.env("__GLX_VENDOR_LIBRARY_NAME", "nvidia")
hl.env("NVD_BACKEND", "direct")
-- Qt's Wayland EGL backend drops to the 60 Hz basic render loop on NVIDIA (docs/quickshell.md).
hl.env("QSG_RHI_BACKEND", "vulkan")
