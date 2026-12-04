import QtQuick
import qs

// Selectable option card with accent border and uniform hover/press wash.
Pressable {
    id: root

    property bool selected: false
    property bool showBackground: true

    radius: Metrics.rCard
    showFill: false
    pressScale: 0.98

    Rectangle {
        anchors.fill: parent
        radius: root.radius
        visible: root.showBackground
        color: root.selected ? Theme.accentSurface : Theme.raised
        antialiasing: true

        Behavior on color {
            Tint {
                duration: Motion.quick
            }
        }
    }

    Rectangle {
        z: 10
        anchors.fill: parent
        radius: root.radius
        color: root.pressed ? Theme.fillPress : root.hovered ? Theme.fillHover : "transparent"
        border.width: root.selected ? 2 : Metrics.hairline
        border.color: root.selected ? Theme.accent : Theme.separator
        antialiasing: true

        Behavior on color {
            Tint {}
        }
        Behavior on border.color {
            Tint {
                duration: Motion.quick
            }
        }
    }
}
