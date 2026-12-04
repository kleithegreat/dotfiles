import QtQuick
import qs
import qs.ui as Ui

// One page of the bar's drawer. `Plate` draws the shape this page sizes; the page only fades.
Item {
    id: root

    property bool shown: false
    property int panelWidth: Metrics.panelWide
    // Declared by the content: derived from the holder it is a binding loop ([[quickshell]]).
    property int contentHeight: 0
    property int panelHeight: contentHeight + (padded ? Metrics.panelInset * 2 : 0)
    property bool padded: true

    default property alias content: body.data

    anchors.horizontalCenter: parent.horizontalCenter
    width: panelWidth
    height: panelHeight
    visible: shown || opacity > 0.001
    layer.enabled: root.visible && (root.opacity < 0.999 || Math.abs(root.drop) > 0.01 || (root.parent !== null && Math.abs(root.parent.width - root.width) > 0.5))
    layer.smooth: true

    // The contents settle a beat after the shape starts to open, from just above.
    opacity: shown ? 1 : 0
    property real drop: shown ? 0 : -6
    transform: Translate {
        y: root.drop
    }

    Ui.Reveal on opacity {
        shownValue: 1
        enterDelay: Motion.follow
        enterDuration: Motion.quick
        enterCurve: Motion.standard
        exitDuration: Motion.instant
        exitCurve: Motion.standard
    }
    Ui.Reveal on drop {
        shownValue: 0
        enterDelay: Motion.follow
        enterDuration: Motion.quick
        exitDuration: Motion.instant
    }

    Item {
        id: body
        anchors.fill: parent
        anchors.margins: root.padded ? Metrics.panelInset : 0
    }
}
