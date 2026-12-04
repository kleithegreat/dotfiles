import QtQuick
import QtQuick.Layouts
import qs
import qs.ui as Ui
import qs.services as Sys

Ui.Scroll {
    id: root

    contentHeight: body.height

    component FontPreview: Ui.Card {
        id: preview

        required property string family
        required property int pointSize
        required property string sample

        Layout.fillWidth: true
        implicitHeight: sampleText.implicitHeight + Metrics.s3 * 2

        Text {
            id: sampleText
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: Metrics.s3
            text: preview.sample
            font.family: preview.family
            font.pointSize: preview.pointSize
            color: Theme.text
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
            renderType: Text.NativeRendering
        }
    }

    component FontOption: Ui.Pressable {
        id: option

        required property string key
        required property string family
        required property string label
        required property string glyph
        required property int glyphSize
        readonly property bool selected: Sys.Appearance.value(key, "") === family
        readonly property bool installed: Catalog.available(family)

        Layout.fillWidth: true
        implicitHeight: optionRow.implicitHeight + Metrics.s2 * 2
        radius: Metrics.rCard
        showFill: false
        pressScale: 0.98
        opacity: installed ? 1 : 0.45
        onClicked: Sys.Appearance.set(key, family)

        Rectangle {
            anchors.fill: parent
            radius: parent.radius
            color: option.selected ? Theme.accentSurface : Theme.raised
            border.width: option.selected ? 2 : Metrics.hairline
            border.color: option.selected ? Theme.accent : Theme.separator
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
            id: optionRow
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: Metrics.s2 + 2
            spacing: Metrics.s3

            Text {
                text: option.glyph
                font.family: option.family
                font.pixelSize: option.glyphSize
                font.weight: Font.Medium
                color: option.selected ? Theme.accent : Theme.text
                renderType: Text.NativeRendering
            }

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 0

                Ui.Label {
                    Layout.fillWidth: true
                    text: option.label
                    role: "callout"
                    font.weight: option.selected ? Theme.weightMedium : Theme.weightRegular
                    color: option.selected ? Theme.text : Theme.textSecondary
                    elide: Text.ElideRight
                }

                Ui.Label {
                    text: "Not installed"
                    role: "caption"
                    color: Theme.textQuaternary
                    visible: !option.installed
                }
            }

            Ui.Icon {
                name: "circle-check-filled"
                size: Metrics.iconSm
                color: Theme.accent
                visible: option.selected
            }
        }

        Rectangle {
            anchors.fill: parent
            radius: parent.radius
            color: option.pressed ? Theme.fillPress : option.hovered ? Theme.fillHover : "transparent"
            antialiasing: true

            Behavior on color {
                Ui.Tint {}
            }
        }
    }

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

            FontPreview {
                family: Sys.Appearance.value("system_font", "")
                pointSize: Sys.Appearance.value("font_size", 11)
                sample: "Whereas disregard and contempt for human rights have resulted"
            }

            GridLayout {
                Layout.fillWidth: true
                columns: 2
                columnSpacing: Metrics.s2
                rowSpacing: Metrics.s2

                Repeater {
                    model: Catalog.systemFonts

                    FontOption {
                        required property string modelData

                        key: "system_font"
                        family: modelData
                        label: modelData
                        glyph: "Aa"
                        glyphSize: 20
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

            FontPreview {
                family: Sys.Appearance.value("mono_font", "")
                pointSize: Sys.Appearance.value("mono_font_size", 11)
                sample: "somethingHappened :: a -> Maybe (Maybe a)\nsomethingHappened _ = Just Nothing"
            }

            GridLayout {
                Layout.fillWidth: true
                columns: 2
                columnSpacing: Metrics.s2
                rowSpacing: Metrics.s2

                Repeater {
                    model: Catalog.monoFonts

                    FontOption {
                        required property var modelData

                        key: "mono_font"
                        family: modelData.value
                        label: modelData.label
                        glyph: "01"
                        glyphSize: 18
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
