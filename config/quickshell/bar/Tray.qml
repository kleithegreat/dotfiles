import QtQuick
import Quickshell.Services.SystemTray
import qs
import qs.ui as Ui

// App-owned icons live in a drawer, so they never set the bar's width.
BarItem {
    id: root

    required property ShellState state

    readonly property bool open: state.isOpen("tray")

    visible: SystemTray.items.values.length > 0
    contentWidth: Metrics.iconSm
    hint: SystemTray.items.values.length + " tray items"
    onActivated: anchor => root.state.open("tray", anchor)

    Ui.Icon {
        anchors.centerIn: parent
        name: "chevron-left"
        size: Metrics.iconSm
        color: root.open ? Theme.text : Theme.textTertiary
        rotation: root.open ? 90 : -90

        Behavior on rotation {
            Ui.Anim {
                duration: Motion.quick
                easing.bezierCurve: Motion.spring
            }
        }
    }
}
