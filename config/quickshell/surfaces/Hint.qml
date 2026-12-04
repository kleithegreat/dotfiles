import QtQuick
import Quickshell
import Quickshell.Wayland
import qs
import qs.ui as Ui
import qs.services as Sys

PanelWindow {
    id: window

    anchors.top: true
    anchors.left: true
    anchors.right: true
    margins.top: Metrics.detachment - Metrics.s1 - bubble.shadowPad
    implicitHeight: bubble.height + bubble.shadowPad * 2
    color: "transparent"
    visible: Sys.Hint.showing || bubble.opacity > 0.001
    exclusionMode: ExclusionMode.Ignore
    mask: Region {}
    WlrLayershell.namespace: "quickshell:hint"
    WlrLayershell.layer: WlrLayer.Overlay

    // The strip's own width lags one map behind; the screen's does not.
    readonly property real span: window.screen ? window.screen.width : 0
    readonly property real targetWidth: caption.implicitWidth + Metrics.s4 * 2
    readonly property real targetX: Math.max(Metrics.gap, Math.min(window.span - targetWidth - Metrics.gap, Sys.Hint.anchor - targetWidth / 2))

    Ui.Spring {
        id: widthSpring
        to: window.targetWidth
        animate: Sys.Hint.showing
    }

    Ui.Spring {
        id: xSpring
        to: window.targetX
        animate: Sys.Hint.showing
    }

    Ui.Surface {
        id: bubble

        x: xSpring.value
        y: bubble.shadowPad
        width: widthSpring.value
        height: Metrics.controlHeight + Metrics.s1
        radius: height / 2
        elevation: 18

        opacity: Sys.Hint.showing ? 1 : 0
        flatten: emergeAnim.running || fadeAnim.running || xSpring.running || widthSpring.running

        property real emerge: Sys.Hint.showing ? 1 : Motion.emergeScale

        transform: Scale {
            xScale: bubble.emerge
            yScale: bubble.emerge
            origin.x: Math.max(0, Math.min(bubble.width, Sys.Hint.anchor - bubble.x))
            origin.y: 0
        }

        Ui.Reveal on emerge {
            id: emergeAnim
            shownValue: 1
            enterDuration: Motion.quick
            exitDuration: Motion.instant
        }

        Ui.Reveal on opacity {
            id: fadeAnim
            shownValue: 1
            enterDuration: Motion.quick
            exitDuration: Motion.instant
            enterCurve: Motion.standard
            exitCurve: Motion.standard
        }

        Ui.Label {
            id: caption
            anchors.centerIn: parent
            text: Sys.Hint.text
            role: "caption"
            color: Theme.text
        }
    }
}
