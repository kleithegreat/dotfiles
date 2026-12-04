import QtQuick
import qs

// Segmented control with a spring-gliding thumb; never scrolls horizontally.
Rectangle {
    id: root

    property var options: []
    property string current: ""
    property bool fullWidth: false

    signal picked(string value)

    onOptionsChanged: {
        pill.placed = false;
        pill.target = null;
    }

    implicitHeight: Metrics.controlHeight + 4
    implicitWidth: fullWidth ? 200 : row.implicitWidth + 4
    radius: Metrics.rControl + 2
    color: Theme.fillTrack
    border.width: Metrics.hairline
    border.color: Theme.withAlpha(Theme.separator, 0.6)
    antialiasing: true

    Item {
        anchors.fill: parent
        anchors.margins: 2

        Rectangle {
            id: pill

            // Set by the option that becomes chosen ([[quickshell]]).
            property Item target: null
            property bool placed: false

            onTargetChanged: {
                if (target)
                    Qt.callLater(() => pill.placed = true);
            }

            Spring {
                id: xSpring
                to: pill.target ? pill.target.x : 0
                animate: pill.placed
                omega: Motion.springSnappyFrequency
                zeta: Motion.springSnappyDamping
            }

            Spring {
                id: wSpring
                to: pill.target ? pill.target.width : 0
                animate: pill.placed
                omega: Motion.springSnappyFrequency
                zeta: Motion.springSnappyDamping
            }

            visible: target !== null && target.chosen
            x: xSpring.value
            y: 0
            width: Math.max(0, wSpring.value)
            height: parent.height
            radius: Metrics.rControl
            color: Theme.dark ? Theme.mix(Theme.raised, Theme.text, 0.08) : Theme.base
            border.width: Metrics.hairline
            border.color: Theme.rim
            antialiasing: true

            Behavior on color {
                Tint {}
            }
        }

        Row {
            id: row
            anchors.fill: parent
            spacing: 2

            Repeater {
                model: root.options

                Pressable {
                    id: option

                    required property var modelData
                    readonly property string value: modelData.value !== undefined ? String(modelData.value) : String(modelData)
                    readonly property string label: modelData.label !== undefined ? String(modelData.label) : String(modelData)
                    readonly property bool chosen: root.current === option.value

                    function syncTarget() {
                        if (chosen)
                            pill.target = option;
                    }

                    onChosenChanged: syncTarget()
                    onXChanged: syncTarget()
                    onWidthChanged: syncTarget()
                    Component.onCompleted: syncTarget()

                    height: parent.height
                    implicitWidth: caption.implicitWidth + Metrics.s3 * 2
                    width: root.fullWidth ? Math.max(0, (row.width - row.spacing * Math.max(0, root.options.length - 1)) / Math.max(1, root.options.length)) : implicitWidth
                    radius: Metrics.rControl
                    showFill: !chosen
                    pressScale: 0.97
                    onClicked: root.picked(option.value)

                    Label {
                        id: caption
                        anchors.centerIn: parent
                        width: Math.min(implicitWidth, Math.max(0, parent.width - Metrics.s2))
                        horizontalAlignment: Text.AlignHCenter
                        elide: Text.ElideRight
                        text: option.label
                        role: "callout"
                        font.weight: option.chosen ? Theme.weightMedium : Theme.weightRegular
                        color: option.chosen ? Theme.text : Theme.textSecondary
                    }
                }
            }
        }
    }
}
