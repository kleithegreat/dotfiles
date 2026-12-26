import QtQuick
import Quickshell.Services.SystemTray
import qs
import qs.ui as Ui

// App-owned icons live in a drawer, so they never set the bar's width.
BarItem {
    id: root

    readonly property bool open: shell !== null && shell.isOpen("tray")

    visible: SystemTray.items.values.length > 0
    contentWidth: Metrics.barIcon
    surface: "tray"
    hint: SystemTray.items.values.length + " tray items"

    Ui.Icon {
        anchors.centerIn: parent
        name: "chevron-left"
        size: Metrics.barIcon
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
