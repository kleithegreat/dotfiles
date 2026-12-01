import Quickshell
import Quickshell.Hyprland
import Quickshell.Wayland
import QtQuick
import qs.surfaces as Surfaces
import qs.services as Sys

Scope {
    id: shell

    readonly property ShellState state: ShellState {}

    // Fallback only: the daemon's answer wins ([[quickshell]], [[desktopctl]]).
    readonly property string primaryMonitor: {
        const monitors = Hyprland.monitors.values;
        let fallback = "";
        for (let i = 0; i < monitors.length; i++) {
            const monitor = monitors[i];
            if (!monitor || monitor.id < 0 || monitor.name === "FALLBACK")
                continue;
            if (fallback === "")
                fallback = monitor.name;
            if (monitor.name === Sys.Displays.primaryOutput)
                return monitor.name;
        }
        return fallback;
    }

    readonly property var primaryScreen: {
        if (primaryMonitor === "")
            return null;
        const screens = Quickshell.screens;
        for (let i = 0; i < screens.length; i++) {
            const monitor = Hyprland.monitorFor(screens[i]);
            if (monitor && monitor.name === primaryMonitor)
                return screens[i];
        }
        return null;
    }

    // Load-bearing: singletons that poll or subscribe exist only once referenced.
    Component.onCompleted: {
        void Sys.Desktopctl.ready;
        void Sys.Network.label;
        void Sys.Bluetooth.available;
        void Sys.Audio.percent;
        void Sys.Brightness.available;
        void Sys.Power.present;
        void Sys.Notifications.historyCount;
        void Sys.Compositor.blurEnabled;
        void Sys.Mullvad.state;
        void Sys.Tailscale.state;
        void Sys.NightLight.mode;
        void Sys.SessionRestore.restorable;
        void Sys.Appearance.state;
        void Sys.Displays.primaryOutput;
        void Sys.AirPods.connected;
        void Sys.AirDrop.available;
        void Sys.Input.sensitivity;
        void Sys.FocusTime.today;
        Sys.Idle.applyBootDefault();
    }

    // Lifetime follows Hyprland's monitor list, not Quickshell.screens ([[quickshell]]).
    Loader {
        active: shell.primaryScreen !== null

        sourceComponent: Scope {
            // The overlay draws the bar but cannot reserve its strip: a surface anchored to every edge has no zone.
            PanelWindow {
                screen: shell.primaryScreen
                anchors {
                    top: true
                    left: true
                    right: true
                }
                implicitHeight: 1
                exclusiveZone: Metrics.barMargin + Metrics.barHeight
                color: "transparent"
                mask: Region {}
                WlrLayershell.namespace: "quickshell:zone"
            }

            Surfaces.Overlay {
                screen: shell.primaryScreen
                state: shell.state
            }
        }
    }

    // Every surface names the bar's screen; see docs/quickshell.md.
    Surfaces.Hint {
        screen: shell.primaryScreen
    }

    Surfaces.Osd {
        screen: shell.primaryScreen
    }

    Surfaces.Toasts {
        screen: shell.primaryScreen
    }

    Surfaces.Banners {
        screen: shell.primaryScreen
    }

    Surfaces.Proximity {
        screen: shell.primaryScreen
    }

    Surfaces.AirDrop {
        screen: shell.primaryScreen
    }

    // Shortcut names are surface names; config/hypr/keybinds.lua binds them.
    Variants {
        model: ["session", "notifications", "settings"]

        GlobalShortcut {
            required property string modelData

            name: modelData
            onPressed: shell.state.open(modelData)
        }
    }
}
