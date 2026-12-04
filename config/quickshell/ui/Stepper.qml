import QtQuick
import qs

// Unified capsule stepper with optional sign prefix and unit suffix.
Rectangle {
    id: root

    property int value: 0
    required property int minimum
    required property int maximum
    property string suffix: ""
    property bool signed: false

    signal changed(int value)

    function nudge(delta) {
        const next = Math.max(minimum, Math.min(maximum, value + delta));
        if (next !== value)
            root.changed(next);
    }

    implicitWidth: row.implicitWidth
    implicitHeight: Metrics.controlHeight
    radius: Metrics.rControl
    color: Theme.fillTrack
    border.width: Metrics.hairline
    border.color: Theme.withAlpha(Theme.separator, 0.6)
    antialiasing: true

    Row {
        id: row
        anchors.fill: parent
        spacing: 0

        Pressable {
            implicitWidth: Metrics.s6 + 2
            height: parent.height
            radius: Metrics.rControl
            interactive: root.value > root.minimum
            opacity: interactive ? 1 : 0.35
            onClicked: root.nudge(-1)

            Label {
                anchors.centerIn: parent
                text: "−"
                role: "body"
                color: Theme.textSecondary
            }
        }

        Rectangle {
            width: Metrics.hairline
            height: parent.height - Metrics.s2
            anchors.verticalCenter: parent.verticalCenter
            color: Theme.separator
        }

        Label {
            anchors.verticalCenter: parent.verticalCenter
            width: Math.max(Metrics.s8 + Metrics.s1, implicitWidth + Metrics.s2)
            text: (root.signed && root.value > 0 ? "+" : "") + root.value + root.suffix
            role: "callout"
            color: Theme.text
            numeric: true
            horizontalAlignment: Text.AlignHCenter
        }

        Rectangle {
            width: Metrics.hairline
            height: parent.height - Metrics.s2
            anchors.verticalCenter: parent.verticalCenter
            color: Theme.separator
        }

        Pressable {
            implicitWidth: Metrics.s6 + 2
            height: parent.height
            radius: Metrics.rControl
            interactive: root.value < root.maximum
            opacity: interactive ? 1 : 0.35
            onClicked: root.nudge(1)

            Label {
                anchors.centerIn: parent
                text: "+"
                role: "body"
                color: Theme.textSecondary
            }
        }
    }
}
