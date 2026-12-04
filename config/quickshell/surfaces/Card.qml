import QtQuick
import Quickshell
import Quickshell.Wayland
import QtQuick.Layouts
import qs
import qs.ui as Ui

// Rises from the bottom edge for something nearby: an AirPods case, an AirDrop offer.
PanelWindow {
    id: window

    property string live: ""
    // Kept through the exit so the card does not go blank while it leaves.
    property string step: ""
    property bool shown: live !== ""
    default property alias content: body.data

    onLiveChanged: {
        if (live !== "")
            step = live;
    }

    readonly property int cardElevation: 30
    readonly property int pad: Metrics.shadowReach(cardElevation)

    anchors.bottom: true
    margins.bottom: Metrics.detachment - pad
    implicitWidth: 340 + pad * 2
    implicitHeight: card.height + pad * 2
    color: "transparent"
    visible: shown || card.opacity > 0.001
    exclusionMode: ExclusionMode.Ignore
    mask: Region {
        x: card.x
        y: card.y
        width: card.width
        height: card.height
    }
    WlrLayershell.layer: WlrLayer.Overlay

    Ui.Surface {
        id: card

        x: window.pad
        y: window.pad
        width: 340
        height: body.implicitHeight + Metrics.s5 * 2
        radius: Metrics.rPanel
        elevation: window.cardElevation

        opacity: window.shown ? 1 : 0
        property real rise: window.shown ? 0 : 48
        transform: Translate {
            y: card.rise
        }

        Behavior on opacity {
            Ui.Anim {
                duration: Motion.settled
            }
        }
        Ui.Reveal on rise {
            shownValue: 0
        }

        ColumnLayout {
            id: body

            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: Metrics.s5
            spacing: Metrics.s4

            // The contents rise a beat behind the card.
            opacity: window.shown ? 1 : 0
            property real lift: window.shown ? 0 : 12
            transform: Translate {
                y: body.lift
            }

            Ui.Reveal on opacity {
                shownValue: 1
                enterDelay: Motion.follow
                enterDuration: Motion.quick
                enterCurve: Motion.standard
            }
            Ui.Reveal on lift {
                shownValue: 0
                enterDelay: Motion.follow
            }
        }
    }
}
