import QtQuick
import Quickshell.Hyprland
import QtQuick.Layouts
import qs
import qs.ui as Ui
import qs.services as Sys

// The bar's contents; `Plate` draws the bar itself, as one shape with its drawers.
Item {
    id: bar

    required property ShellState state

    anchors.fill: parent

    Clock {
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.verticalCenter: parent.verticalCenter
        hint: "Calendar and weather"
        surface: "calendar"
        onMoved: (name, at) => bar.state.setOrigin(name, at)
        onActivated: anchor => bar.state.open("calendar", anchor)
    }

    RowLayout {
        anchors.left: parent.left
        anchors.verticalCenter: parent.verticalCenter
        anchors.leftMargin: Metrics.barInset
        spacing: Metrics.barSpacing

        RowLayout {
            spacing: Metrics.barSpacing

            Workspaces {}

            Glyph {
                icon: "layout"
                hint: "Workspace overview"
                // hyprexpo's expo() returns nil; the IPC needs a dispatcher handed back.
                onActivated: Hyprland.dispatch('(function() hl.plugin.hyprexpo.expo("toggle") return hl.dsp.no_op() end)()')
            }
        }

        NowPlaying {
            hint: "Now playing"
            surface: "media"
            onMoved: (name, at) => bar.state.setOrigin(name, at)
            onActivated: anchor => bar.state.open("media", anchor)
        }
    }

    RowLayout {
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        anchors.rightMargin: Metrics.barInset
        spacing: Metrics.barSpacing

        Tray {
            state: bar.state
        }

        RowLayout {
            spacing: 2

            Status {
                surface: "control"
                onMoved: (name, at) => bar.state.setOrigin(name, at)
                hint: Sys.Network.label + " · " + Sys.Audio.percent + "% volume" + (Sys.Power.present ? " · " + Sys.Power.percent + "% battery" : "")
                onActivated: anchor => bar.state.open("control", anchor)
            }

            Glyph {
                icon: Sys.Notifications.dnd ? "bell-off" : "bell"
                badge: Sys.Notifications.historyCount > 0 && !Sys.Notifications.dnd
                surface: "notifications"
                onMoved: (name, at) => bar.state.setOrigin(name, at)
                hint: Sys.Notifications.dnd ? "Do Not Disturb" : Sys.Notifications.historyCount > 0 ? Sys.Notifications.historyCount + " notifications" : "Notifications"
                tint: Sys.Notifications.dnd ? Theme.textQuaternary : hovered ? Theme.text : Theme.textSecondary
                onActivated: anchor => bar.state.open("notifications", anchor)
            }

            Glyph {
                icon: "power"
                surface: "session"
                onMoved: (name, at) => bar.state.setOrigin(name, at)
                hint: "Session"
                tint: hovered ? Theme.critical : Theme.textSecondary
                onActivated: anchor => bar.state.open("session", anchor)
            }
        }
    }
}
