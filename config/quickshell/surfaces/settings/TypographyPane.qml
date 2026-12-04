import QtQuick
import QtQuick.Layouts
import qs
import qs.ui as Ui
import qs.services as Sys

Ui.Scroll {
    id: root

    contentHeight: body.height

    readonly property string systemFont: Sys.Appearance.value("system_font", "")
    readonly property string monoFont: Sys.Appearance.value("mono_font", "")

    ColumnLayout {
        id: body
        width: root.width
        spacing: Metrics.s4

        ColumnLayout {
            Layout.fillWidth: true
            spacing: Metrics.s2

            Ui.Label {
                text: "Interface"
                role: "section"
                Layout.leftMargin: Metrics.s3
            }

            GridLayout {
                Layout.fillWidth: true
                columns: 2
                columnSpacing: Metrics.s2
                rowSpacing: Metrics.s2

                Repeater {
                    model: Catalog.systemFonts

                    Ui.Pressable {
                        id: fontCard

                        required property string modelData
                        readonly property bool selected: root.systemFont === modelData
                        readonly property bool installed: Catalog.available(modelData)

                        Layout.fillWidth: true
                        implicitHeight: fontCol.implicitHeight + Metrics.s2 * 2
                        radius: Metrics.rCard
                        showFill: false
                        pressScale: 0.98
                        opacity: installed ? 1 : 0.45
                        onClicked: Sys.Appearance.set("system_font", fontCard.modelData)

                        Rectangle {
                            anchors.fill: parent
                            radius: parent.radius
                            color: fontCard.selected ? Theme.accentSurface : Theme.raised
                            border.width: fontCard.selected ? 2 : Metrics.hairline
                            border.color: fontCard.selected ? Theme.accent : Theme.separator
                            antialiasing: true

                            Behavior on color {
                                Ui.Tint {
                                    duration: Motion.quick
                                }
                            }
                            Behavior on border.color {
                                Ui.Tint {
                                    duration: Motion.quick
                                }
                            }
                        }

                        RowLayout {
                            id: fontCol
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.top: parent.top
                            anchors.margins: Metrics.s2 + 2
                            spacing: Metrics.s3

                            Text {
                                text: "Aa"
                                font.family: fontCard.modelData
                                font.pixelSize: 20
                                font.weight: Font.Medium
                                color: fontCard.selected ? Theme.accent : Theme.text
                                renderType: Text.NativeRendering
                            }

                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 0

                                Ui.Label {
                                    Layout.fillWidth: true
                                    text: fontCard.modelData
                                    role: "callout"
                                    font.weight: fontCard.selected ? Theme.weightMedium : Theme.weightRegular
                                    color: fontCard.selected ? Theme.text : Theme.textSecondary
                                    elide: Text.ElideRight
                                }

                                Ui.Label {
                                    text: "Not installed"
                                    role: "caption"
                                    color: Theme.textQuaternary
                                    visible: !fontCard.installed
                                }
                            }

                            Ui.Icon {
                                name: "circle-check-filled"
                                size: Metrics.iconSm
                                color: Theme.accent
                                visible: fontCard.selected
                            }
                        }

                        Rectangle {
                            anchors.fill: parent
                            radius: parent.radius
                            color: fontCard.pressed ? Theme.fillPress : fontCard.hovered ? Theme.fillHover : "transparent"
                            antialiasing: true

                            Behavior on color {
                                Ui.Tint {}
                            }
                        }
                    }
                }
            }

            Ui.Group {
                Ui.ListRow {
                    Layout.fillWidth: true
                    title: "Base size"
                    interactive: false

                    Ui.Stepper {
                        anchors.verticalCenter: parent.verticalCenter
                        value: Sys.Appearance.value("font_size", 11)
                        minimum: 8
                        maximum: 20
                        suffix: " pt"
                        onChanged: next => Sys.Appearance.set("font_size", next)
                    }
                }

                Ui.Divider {
                    inset: Metrics.rowInset
                }

                Ui.ListRow {
                    Layout.fillWidth: true
                    title: "Shell offset"
                    interactive: false

                    Ui.Stepper {
                        anchors.verticalCenter: parent.verticalCenter
                        value: Sys.Appearance.value("quickshell_font_size_offset", 0)
                        minimum: -4
                        maximum: 8
                        signed: true
                        suffix: " pt"
                        onChanged: next => Sys.Appearance.set("quickshell_font_size_offset", next)
                    }
                }

                Ui.Divider {
                    inset: Metrics.rowInset
                }

                Ui.ListRow {
                    Layout.fillWidth: true
                    title: "GTK offset"
                    interactive: false

                    Ui.Stepper {
                        anchors.verticalCenter: parent.verticalCenter
                        value: Sys.Appearance.value("gtk_font_size_offset", 0)
                        minimum: -4
                        maximum: 8
                        signed: true
                        suffix: " pt"
                        onChanged: next => Sys.Appearance.set("gtk_font_size_offset", next)
                    }
                }

                Ui.Divider {
                    inset: Metrics.rowInset
                }

                Ui.ListRow {
                    Layout.fillWidth: true
                    title: "Qt offset"
                    interactive: false

                    Ui.Stepper {
                        anchors.verticalCenter: parent.verticalCenter
                        value: Sys.Appearance.value("qt_font_size_offset", 0)
                        minimum: -4
                        maximum: 8
                        signed: true
                        suffix: " pt"
                        onChanged: next => Sys.Appearance.set("qt_font_size_offset", next)
                    }
                }
            }
        }

        ColumnLayout {
            Layout.fillWidth: true
            spacing: Metrics.s2

            Ui.Label {
                text: "Monospace"
                role: "section"
                Layout.leftMargin: Metrics.s3
            }

            GridLayout {
                Layout.fillWidth: true
                columns: 2
                columnSpacing: Metrics.s2
                rowSpacing: Metrics.s2

                Repeater {
                    model: Catalog.monoFonts

                    Ui.Pressable {
                        id: monoCard

                        required property var modelData
                        readonly property bool selected: root.monoFont === modelData.value
                        readonly property bool installed: Catalog.available(modelData.value)

                        Layout.fillWidth: true
                        implicitHeight: monoCol.implicitHeight + Metrics.s2 * 2
                        radius: Metrics.rCard
                        showFill: false
                        pressScale: 0.98
                        opacity: installed ? 1 : 0.45
                        onClicked: Sys.Appearance.set("mono_font", monoCard.modelData.value)

                        Rectangle {
                            anchors.fill: parent
                            radius: parent.radius
                            color: monoCard.selected ? Theme.accentSurface : Theme.raised
                            border.width: monoCard.selected ? 2 : Metrics.hairline
                            border.color: monoCard.selected ? Theme.accent : Theme.separator
                            antialiasing: true

                            Behavior on color {
                                Ui.Tint {
                                    duration: Motion.quick
                                }
                            }
                            Behavior on border.color {
                                Ui.Tint {
                                    duration: Motion.quick
                                }
                            }
                        }

                        RowLayout {
                            id: monoCol
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.top: parent.top
                            anchors.margins: Metrics.s2 + 2
                            spacing: Metrics.s3

                            Text {
                                text: "01"
                                font.family: monoCard.modelData.value
                                font.pixelSize: 18
                                font.weight: Font.Medium
                                color: monoCard.selected ? Theme.accent : Theme.text
                                renderType: Text.NativeRendering
                            }

                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 0

                                Ui.Label {
                                    Layout.fillWidth: true
                                    text: monoCard.modelData.label
                                    role: "callout"
                                    font.weight: monoCard.selected ? Theme.weightMedium : Theme.weightRegular
                                    color: monoCard.selected ? Theme.text : Theme.textSecondary
                                    elide: Text.ElideRight
                                }

                                Ui.Label {
                                    text: "Not installed"
                                    role: "caption"
                                    color: Theme.textQuaternary
                                    visible: !monoCard.installed
                                }
                            }

                            Ui.Icon {
                                name: "circle-check-filled"
                                size: Metrics.iconSm
                                color: Theme.accent
                                visible: monoCard.selected
                            }
                        }

                        Rectangle {
                            anchors.fill: parent
                            radius: parent.radius
                            color: monoCard.pressed ? Theme.fillPress : monoCard.hovered ? Theme.fillHover : "transparent"
                            antialiasing: true

                            Behavior on color {
                                Ui.Tint {}
                            }
                        }
                    }
                }
            }

            Ui.Group {
                Ui.ListRow {
                    Layout.fillWidth: true
                    title: "Base size"
                    interactive: false

                    Ui.Stepper {
                        anchors.verticalCenter: parent.verticalCenter
                        value: Sys.Appearance.value("mono_font_size", 11)
                        minimum: 8
                        maximum: 22
                        suffix: " pt"
                        onChanged: next => Sys.Appearance.set("mono_font_size", next)
                    }
                }
            }
        }

        ColumnLayout {
            Layout.fillWidth: true
            spacing: Metrics.s2

            Ui.Label {
                text: "App monospace offsets"
                role: "section"
                Layout.leftMargin: Metrics.s3
            }

            GridLayout {
                Layout.fillWidth: true
                columns: 2
                columnSpacing: Metrics.s2
                rowSpacing: Metrics.s2

                Repeater {
                    model: [
                        { key: "alacritty_mono_font_size_offset", label: "Alacritty" },
                        { key: "ghostty_mono_font_size_offset", label: "Ghostty" },
                        { key: "vscode_mono_font_size_offset", label: "VS Code" },
                        { key: "zed_mono_font_size_offset", label: "Zed" },
                        { key: "neovide_mono_font_size_offset", label: "Neovide" },
                        { key: "gtk_mono_font_size_offset", label: "GTK" },
                        { key: "qt_mono_font_size_offset", label: "Qt" }
                    ]

                    Ui.Card {
                        id: offsetCard
                        required property var modelData

                        Layout.fillWidth: true
                        implicitHeight: Metrics.rowHeight + Metrics.s2 * 2

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: Metrics.s3
                            anchors.rightMargin: Metrics.s2
                            spacing: Metrics.s2

                            Ui.Label {
                                Layout.fillWidth: true
                                text: offsetCard.modelData.label
                                role: "callout"
                                color: Theme.text
                                elide: Text.ElideRight
                            }

                            Ui.Stepper {
                                value: Sys.Appearance.value(offsetCard.modelData.key, 0)
                                minimum: -6
                                maximum: 8
                                signed: true
                                suffix: " pt"
                                onChanged: next => Sys.Appearance.set(offsetCard.modelData.key, next)
                            }
                        }
                    }
                }
            }
        }
    }
}
