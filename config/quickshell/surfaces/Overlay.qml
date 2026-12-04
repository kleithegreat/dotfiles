import QtQuick
import Quickshell
import Quickshell.Wayland
import Quickshell.Hyprland
import qs
import qs.bar as Bar
import qs.ui as Ui

// The bar, its drawers and the modal: one window that never unmaps ([[quickshell]]).
PanelWindow {
    id: overlay

    required property ShellState state

    readonly property bool scrimmed: state.current === "settings"

    anchors {
        top: true
        bottom: true
        left: true
        right: true
    }
    color: "transparent"
    exclusionMode: ExclusionMode.Ignore
    WlrLayershell.namespace: "quickshell:bar"
    // Fullscreen windows cover the bar, but not a surface opened or closing over them.
    WlrLayershell.layer: state.open_ || plate.open || settings.visible || scrim.visible ? WlrLayer.Overlay : WlrLayer.Top
    // Never Exclusive: it drops the focus grab ([[quickshell]]).
    WlrLayershell.keyboardFocus: state.open_ ? WlrKeyboardFocus.OnDemand : WlrKeyboardFocus.None

    // Open, every press is ours, so an outside press can dismiss; closed, only the bar's are.
    mask: Region {
        item: overlay.state.open_ ? scope : plate.reach
    }

    HyprlandFocusGrab {
        active: overlay.state.open_
        windows: [overlay]
        onCleared: overlay.state.close()
    }

    // Key events travel up from the focused item, so Escape must live on an ancestor of every surface.
    FocusScope {
        id: scope
        anchors.fill: parent
        focus: true

        Keys.onEscapePressed: overlay.state.close()

        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.AllButtons
            onPressed: overlay.state.close()
        }

        Plate {
            id: plate
            state: overlay.state

            bar: Bar.Bar {
                state: overlay.state
            }

            ControlCenter {
                state: overlay.state
            }

            Calendar {
                state: overlay.state
            }

            NowPlaying {
                state: overlay.state
            }

            NotificationCenter {
                state: overlay.state
            }

            Session {
                state: overlay.state
            }

            Tray {
                state: overlay.state
            }

            TrayMenu {
                state: overlay.state
            }
        }

        Rectangle {
            id: scrim
            anchors.fill: parent
            color: Theme.scrim
            opacity: overlay.scrimmed ? 1 : 0
            visible: opacity > 0.001

            Ui.Reveal on opacity {
                shownValue: 1
                enterCurve: Motion.standard
                exitCurve: Motion.standard
            }
        }

        Settings {
            id: settings
            state: overlay.state
        }
    }
}
