import QtQuick
import QtQuick.Layouts
import qs
import qs.ui as Ui
import qs.services as Sys

Ui.Scroll {
    id: root

    contentHeight: body.height

    property bool saving: false
    property string removing: ""
    property var captured: ["scheme", "icons"]
    property string schemeFilter: "all"

    ColumnLayout {
        id: body
        width: root.width
        spacing: Metrics.s4

        Ui.Group {
            title: "Appearance"

            Ui.ListRow {
                Layout.fillWidth: true
                icon: "night-light"
                title: "Browser dark mode"
                subtitle: "Helium & web content"
                interactive: false

                Ui.Toggle {
                    anchors.verticalCenter: parent.verticalCenter
                    checked: String(Sys.Appearance.value("dark_hint", true)) === "true"
                    onToggled: on => Sys.Appearance.set("dark_hint", on)
                }
            }
        }

        ColumnLayout {
            Layout.fillWidth: true
            spacing: Metrics.s1

            RowLayout {
                Layout.fillWidth: true
                Layout.leftMargin: Metrics.s3
                Layout.rightMargin: Metrics.s1

                Ui.Label {
                    Layout.fillWidth: true
                    text: "Presets"
                    role: "section"
                }

                Ui.Button {
                    text: root.saving ? "Cancel" : "Save Preset"
                    icon: root.saving ? "" : "palette"
                    variant: root.saving ? "plain" : "tinted"
                    onClicked: {
                        root.saving = !root.saving;
                        root.removing = "";
                    }
                }
            }

            Ui.Card {
                Layout.fillWidth: true
                implicitHeight: presetsCol.implicitHeight + Metrics.s1 * 2
                visible: Sys.Appearance.presets.length > 0 || root.saving

                ColumnLayout {
                    id: presetsCol
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.top: parent.top
                    anchors.margins: Metrics.s1
                    spacing: 0

                    Ui.Disclosure {
                        open: root.saving

                        ColumnLayout {
                            Layout.fillWidth: true
                            Layout.margins: Metrics.s2
                            spacing: Metrics.s2

                            Flow {
                                Layout.fillWidth: true
                                spacing: Metrics.s1

                                Repeater {
                                    model: Sys.Appearance.aspects

                                    Ui.Pressable {
                                        id: aspect

                                        required property var modelData
                                        readonly property bool chosen: root.captured.indexOf(aspect.modelData.id) >= 0

                                        implicitWidth: tag.implicitWidth + Metrics.s3 * 2
                                        implicitHeight: Metrics.controlHeight
                                        active: aspect.chosen
                                        onClicked: root.captured = aspect.chosen ? root.captured.filter(id => id !== aspect.modelData.id) : root.captured.concat([aspect.modelData.id])

                                        Ui.Label {
                                            id: tag
                                            anchors.centerIn: parent
                                            text: aspect.modelData.label
                                            role: "callout"
                                            color: aspect.chosen ? Theme.text : Theme.textSecondary
                                        }
                                    }
                                }
                            }

                            RowLayout {
                                Layout.fillWidth: true
                                spacing: Metrics.s2

                                Ui.Field {
                                    id: presetName
                                    Layout.fillWidth: true
                                    placeholder: "Preset name"
                                    onAccepted: store.clicked()
                                }

                                Ui.Button {
                                    id: store
                                    text: "Save"
                                    variant: "filled"
                                    interactive: presetName.text.trim() !== "" && root.captured.length > 0
                                    onClicked: {
                                        if (Sys.Appearance.savePreset(presetName.text.trim(), root.captured)) {
                                            presetName.text = "";
                                            root.saving = false;
                                        }
                                    }
                                }
                            }

                            Ui.Divider {
                                visible: Sys.Appearance.presets.length > 0
                            }
                        }
                    }

                    Repeater {
                        model: Sys.Appearance.presets

                        ColumnLayout {
                            id: presetEntry
                            required property string modelData
                            required property int index
                            Layout.fillWidth: true
                            spacing: 0

                            Ui.Divider {
                                inset: Metrics.rowInset
                                visible: presetEntry.index > 0
                            }

                            Ui.ListRow {
                                Layout.fillWidth: true
                                icon: "palette"
                                title: presetEntry.modelData
                                onClicked: Sys.Appearance.applyPreset(presetEntry.modelData)

                                Ui.Button {
                                    anchors.verticalCenter: parent.verticalCenter
                                    text: root.removing === presetEntry.modelData ? "Delete" : ""
                                    icon: root.removing === presetEntry.modelData ? "" : "close"
                                    variant: root.removing === presetEntry.modelData ? "destructive" : "plain"
                                    onClicked: {
                                        if (root.removing === presetEntry.modelData) {
                                            Sys.Appearance.deletePreset(presetEntry.modelData);
                                            root.removing = "";
                                        } else {
                                            root.removing = presetEntry.modelData;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        ColumnLayout {
            Layout.fillWidth: true
            spacing: Metrics.s2

            RowLayout {
                Layout.fillWidth: true
                Layout.leftMargin: Metrics.s3

                Ui.Label {
                    Layout.fillWidth: true
                    text: "Color scheme"
                    role: "section"
                }

                Ui.Segmented {
                    options: [
                        { label: "All", value: "all" },
                        { label: "Dark", value: "dark" },
                        { label: "Light", value: "light" }
                    ]
                    current: root.schemeFilter
                    onPicked: value => root.schemeFilter = value
                }
            }

            GridLayout {
                Layout.fillWidth: true
                columns: 2
                columnSpacing: Metrics.s2
                rowSpacing: Metrics.s2

                Repeater {
                    model: Sys.Appearance.schemes

                    Ui.Swatch {
                        id: swatch
                        required property var modelData
                        Layout.fillWidth: true
                        visible: root.schemeFilter === "all" || swatch.polarity === root.schemeFilter
                        scheme: modelData.name
                        source: modelData.path
                        selected: Sys.Appearance.value("color_scheme", "") === modelData.name
                        onClicked: Sys.Appearance.set("color_scheme", modelData.name)
                    }
                }
            }
        }
    }
}
