import QtQuick
import QtQuick.Layouts
import qs

// Inline expandable selector for long option lists without horizontal scrolling.
ColumnLayout {
    id: root

    property var options: []
    property string current: ""
    property string placeholder: "Select"
    property bool open: false

    signal picked(string value)

    readonly property string currentLabel: {
        for (let i = 0; i < options.length; i++) {
            const item = options[i];
            const val = item.value !== undefined ? String(item.value) : String(item);
            if (val === current)
                return item.label !== undefined ? String(item.label) : String(item);
        }
        return placeholder;
    }

    Layout.fillWidth: true
    spacing: Metrics.s1

    Pressable {
        id: trigger
        Layout.fillWidth: true
        implicitHeight: Metrics.controlHeight + 6
        radius: Metrics.rControl
        showFill: false
        pressScale: 0.99
        onClicked: root.open = !root.open

        Rectangle {
            anchors.fill: parent
            radius: parent.radius
            color: trigger.pressed ? Theme.fillPress : trigger.hovered ? Theme.fillActive : Theme.fillTrack
            border.width: Metrics.hairline
            border.color: root.open ? Theme.accent : Theme.separator
            antialiasing: true

            Behavior on color {
                Tint {}
            }
            Behavior on border.color {
                Tint {}
            }
        }

        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: Metrics.s3
            anchors.rightMargin: Metrics.s3
            spacing: Metrics.s2

            Label {
                Layout.fillWidth: true
                text: root.currentLabel
                role: "callout"
                color: Theme.text
                font.weight: Theme.weightMedium
                elide: Text.ElideRight
            }

            Icon {
                name: "chevron-right"
                size: Metrics.iconSm
                color: Theme.textTertiary
                rotation: root.open ? 90 : 0

                Behavior on rotation {
                    Anim {
                        duration: Motion.quick
                        easing.bezierCurve: Motion.spring
                    }
                }
            }
        }
    }

    Disclosure {
        open: root.open

        Rectangle {
            Layout.fillWidth: true
            implicitHeight: listCol.implicitHeight + Metrics.s1 * 2
            radius: Metrics.rControl
            color: Theme.fillTrack
            border.width: Metrics.hairline
            border.color: Theme.separator
            antialiasing: true

            ColumnLayout {
                id: listCol
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.top: parent.top
                anchors.margins: Metrics.s1
                spacing: 1

                Repeater {
                    model: root.options

                    Pressable {
                        id: entry

                        required property var modelData
                        readonly property string value: modelData.value !== undefined ? String(modelData.value) : String(modelData)
                        readonly property string label: modelData.label !== undefined ? String(modelData.label) : String(modelData)
                        readonly property bool selected: root.current === entry.value

                        Layout.fillWidth: true
                        implicitHeight: Metrics.rowHeight
                        active: selected
                        pressScale: 0.99
                        onClicked: {
                            root.picked(entry.value);
                            root.open = false;
                        }

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: Metrics.s3
                            anchors.rightMargin: Metrics.s3
                            spacing: Metrics.s2

                            Label {
                                Layout.fillWidth: true
                                text: entry.label
                                role: "callout"
                                font.weight: entry.selected ? Theme.weightMedium : Theme.weightRegular
                                color: entry.selected ? Theme.text : Theme.textSecondary
                                elide: Text.ElideRight
                            }

                            Icon {
                                name: "circle-check-filled"
                                size: Metrics.iconSm
                                color: Theme.accent
                                visible: entry.selected
                            }
                        }
                    }
                }
            }
        }
    }
}
