import QtQuick
import Quickshell.Hyprland
import QtQuick.Layouts
import qs
import qs.services as Sys

// The bar's contents; `Plate` draws the bar itself, as one shape with its drawers.
Item {
    id: bar

    required property ShellState state

    anchors.fill: parent

    Clock {
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.verticalCenter: parent.verticalCenter
        shell: bar.state
        hint: "Calendar and weather"
        surface: "calendar"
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
            shell: bar.state
            hint: "Now playing"
            surface: "media"
        }
    }

    RowLayout {
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        anchors.rightMargin: Metrics.barInset
        spacing: Metrics.barSpacing

        Tray {
            shell: bar.state
        }

        RowLayout {
            spacing: 2

            Status {
                shell: bar.state
                surface: "control"
                hint: Sys.Network.label + " · " + Sys.Audio.percent + "% volume" + (Sys.Power.present ? " · " + Sys.Power.percent + "% battery" : "")
            }

            Glyph {
                shell: bar.state
                icon: Sys.Notifications.dnd ? "bell-off" : "bell"
                badge: Sys.Notifications.historyCount > 0 && !Sys.Notifications.dnd
                badgeColor: Sys.Notifications.hasCritical ? Theme.critical : Theme.accent
                surface: "notifications"
                hint: Sys.Notifications.dnd ? "Do Not Disturb" : Sys.Notifications.historyCount === 1 ? "1 notification" : Sys.Notifications.historyCount > 1 ? Sys.Notifications.historyCount + " notifications" : "Notifications"
                tint: Sys.Notifications.dnd ? Theme.textQuaternary : hovered ? Theme.text : Theme.textSecondary
            }

            Glyph {
                shell: bar.state
                icon: "power"
                surface: "session"
                hint: "Session"
                tint: hovered ? Theme.critical : Theme.textSecondary
            }
        }
    }
}
