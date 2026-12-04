import QtQuick
import QtQuick.Layouts
import qs
import qs.ui as Ui
import qs.services as Sys

Ui.Scroll {
    id: root

    contentHeight: body.height

    ColumnLayout {
        id: body
        width: root.width
        spacing: Metrics.s4

        Ui.Group {
            title: "Output"

            Ui.SliderRow {
                Layout.fillWidth: true
                Layout.margins: Metrics.s2
                icon: Sys.Audio.icon
                iconColor: Sys.Audio.muted ? Theme.textQuaternary : Theme.textSecondary
                iconInteractive: true
                value: Sys.Audio.volume
                caption: Sys.Audio.percent + "%"
                onIconClicked: Sys.Audio.toggleMute()
                onMoved: level => Sys.Audio.setVolume(level)
            }

            Ui.Divider {
                inset: Metrics.rowInset
            }

            Repeater {
                model: Sys.Audio.sinks

                ColumnLayout {
                    id: sinkRow
                    required property var modelData
                    required property int index
                    readonly property bool chosen: modelData === Sys.Audio.sink

                    Layout.fillWidth: true
                    spacing: 0

                    Ui.Divider {
                        inset: Metrics.rowInset
                        visible: sinkRow.index > 0
                    }

                    Ui.ListRow {
                        Layout.fillWidth: true
                        icon: sinkRow.modelData.description.indexOf("AirPods") >= 0 ? "airpods" : sinkRow.modelData.properties["device.api"] === "bluez5" ? "bluetooth-on" : "volume-high"
                        title: sinkRow.modelData.description
                        selected: sinkRow.chosen
                        onClicked: Sys.Audio.useSink(sinkRow.modelData)

                        Ui.Icon {
                            anchors.verticalCenter: parent.verticalCenter
                            name: "circle-check-filled"
                            size: Metrics.iconSm
                            color: Theme.accent
                            visible: sinkRow.chosen
                        }
                    }
                }
            }

            Ui.ListRow {
                Layout.fillWidth: true
                visible: Sys.Audio.sinks.length === 0
                icon: "volume-mute"
                title: "No output"
                interactive: false
            }

            Ui.Divider {
                inset: Metrics.rowInset
            }

            Ui.ListRow {
                Layout.fillWidth: true
                icon: "volume-mute"
                title: "Mute"
                interactive: false

                Ui.Toggle {
                    anchors.verticalCenter: parent.verticalCenter
                    checked: Sys.Audio.muted
                    onToggled: Sys.Audio.toggleMute()
                }
            }
        }

        Ui.Group {
            title: "Input"

            Ui.ListRow {
                Layout.fillWidth: true
                icon: Sys.Audio.sourceMuted ? "microphone-off" : "microphone"
                title: "Microphone"
                subtitle: Sys.Audio.sourceName !== "" ? Sys.Audio.sourceName : "No input"
                interactive: false

                Ui.Toggle {
                    anchors.verticalCenter: parent.verticalCenter
                    checked: !Sys.Audio.sourceMuted
                    onToggled: Sys.Audio.toggleSourceMute()
                }
            }
        }
    }
}
