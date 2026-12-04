import QtQuick
import qs

Pressable {
    id: root

    property bool checked: false
    // Sent but unconfirmed: shows the value it will have, dimmed.
    property bool pending: false

    signal toggled(bool value)

    implicitWidth: Metrics.toggleWidth
    implicitHeight: Metrics.toggleHeight
    radius: Metrics.rPill
    showFill: false
    pressScale: 0.94
    opacity: !interactive ? 0.4 : pending ? Theme.pendingAlpha : 1.0

    onClicked: root.toggled(!root.checked)

    Behavior on opacity {
        Anim {}
    }

    Rectangle {
        id: track
        anchors.fill: parent
        radius: height / 2
        color: root.checked ? Theme.accent : Theme.fillTrack
        antialiasing: true

        Behavior on color {
            Tint {
                duration: Motion.quick
            }
        }

        readonly property real pad: (height - Metrics.toggleKnob) / 2
        readonly property real knobWidth: root.pressed ? Metrics.toggleKnob + 4 : Metrics.toggleKnob
        readonly property real targetX: root.checked ? width - knobWidth - pad : pad

        Spring {
            id: xSpring
            to: track.targetX
            omega: Motion.springSnappyFrequency
            zeta: Motion.springSnappyDamping
        }

        Rectangle {
            y: track.pad
            x: xSpring.value
            width: track.knobWidth
            height: Metrics.toggleKnob
            radius: height / 2
            color: Qt.rgba(1, 1, 1, 0.97)
            border.width: Metrics.hairline
            border.color: Theme.separator
            antialiasing: true

            Behavior on width {
                Anim {
                    duration: Motion.instant
                }
            }
        }
    }
}
