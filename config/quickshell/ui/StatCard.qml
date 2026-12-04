import QtQuick
import QtQuick.Layouts
import qs

// Telemetry KPI card with optional status indicator and gradient sparkline.
Card {
    id: root

    property string title: ""
    property string value: "—"
    property string detail: ""
    property color statusColor: Theme.accent
    property bool showStatus: true
    property var samples: []
    property color sparkColor: statusColor

    implicitHeight: body.implicitHeight + Metrics.s3 * 2

    ColumnLayout {
        id: body
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.margins: Metrics.s3
        spacing: Metrics.s1

        RowLayout {
            Layout.fillWidth: true
            spacing: Metrics.s1 + 2

            Rectangle {
                Layout.preferredWidth: 7
                Layout.preferredHeight: 7
                radius: 3.5
                color: root.statusColor
                visible: root.showStatus
                antialiasing: true

                Behavior on color {
                    Tint {}
                }
            }

            Label {
                Layout.fillWidth: true
                text: root.title
                role: "section"
                elide: Text.ElideRight
            }
        }

        Label {
            Layout.fillWidth: true
            text: root.value
            role: "title"
            numeric: true
            elide: Text.ElideRight
        }

        Label {
            Layout.fillWidth: true
            text: root.detail
            role: "caption"
            visible: text !== ""
            elide: Text.ElideRight
        }

        Sparkline {
            Layout.fillWidth: true
            Layout.topMargin: Metrics.s1
            implicitHeight: 30
            samples: root.samples
            stroke: root.sparkColor
        }
    }
}
