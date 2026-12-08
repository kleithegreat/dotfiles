import QtQuick
import QtQuick.Layouts
import qs
import qs.ui as Ui
import qs.services as Sys

Ui.Pane {
    id: root

    readonly property string currentCursor: Sys.Appearance.value("cursor_theme", "")
    readonly property int currentCursorSize: Sys.Appearance.value("cursor_size", 24)
    readonly property string currentIcons: Sys.Appearance.value("icon_theme", "")

    Component.onCompleted: {
        Sys.Appearance.ensureCursors();
        Sys.Appearance.ensureIcons();
    }

    function formatThemeName(name) {
        return String(name || "")
            .replace(/-Linux$/i, "")
            .replace(/[-_]+/g, " ")
            .replace(/RosePine/g, "Rosé Pine");
    }

    function cursorDefaultPreview(themeName) {
        const list = Sys.Appearance.cursorPreviews[themeName] || [];
        for (let i = 0; i < list.length; i++) {
            if (list[i].role === "default")
                return list[i].path;
        }
        return list.length > 0 ? list[0].path : "";
    }

    Ui.Group {
        title: "Pointer"

        Repeater {
            model: [
                { key: "sensitivity", label: "Speed", min: -1, max: 1, def: 0, suffix: "", shown: true },
                { key: "scroll_factor", label: "Scrolling", min: 0.2, max: 3, def: 1, suffix: "×", shown: true },
                { key: "touchpad_scroll_factor", label: "Touchpad scrolling", min: 0.05, max: 1.5, def: 0.25, suffix: "×", shown: Sys.Host.touchpad }
            ]

            ColumnLayout {
                id: sliderEntry
                required property var modelData
                required property int index
                Layout.fillWidth: true
                visible: sliderEntry.modelData.shown
                spacing: 0

                Ui.Divider {
                    inset: Metrics.rowInset
                    visible: sliderEntry.index > 0
                }

                Ui.SliderRow {
                    id: sliderRow
                    Layout.fillWidth: true
                    Layout.margins: Metrics.s2
                    label: sliderEntry.modelData.label
                    minimum: sliderEntry.modelData.min
                    maximum: sliderEntry.modelData.max
                    value: Sys.Input.value(sliderEntry.modelData.key, sliderEntry.modelData.def)
                    pending: Sys.Input.staged[sliderEntry.modelData.key] !== undefined
                    caption: Number(sliderRow.shown).toFixed(2) + sliderEntry.modelData.suffix
                    onCommitted: value => Sys.Input.set(sliderEntry.modelData.key, Math.round(value * 100) / 100)
                }
            }
        }

        Ui.Divider {
            inset: Metrics.rowInset
        }

        Ui.ListRow {
            title: "Acceleration"
            interactive: false

            Ui.Segmented {
                anchors.verticalCenter: parent.verticalCenter
                options: [{ label: "Flat", value: "flat" }, { label: "Adaptive", value: "adaptive" }]
                current: Sys.Input.value("accel_profile", "flat")
                onPicked: value => Sys.Input.set("accel_profile", value)
            }
        }
    }

        ColumnLayout {
            Layout.fillWidth: true
            spacing: Metrics.s2

            Ui.Label {
                text: "Cursor"
                role: "section"
                Layout.leftMargin: Metrics.s3
            }

            Ui.Card {
                Layout.fillWidth: true
                implicitHeight: cursorSizeRow.implicitHeight + Metrics.s3 * 2

                RowLayout {
                    id: cursorSizeRow
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.top: parent.top
                    anchors.margins: Metrics.s3
                    spacing: Metrics.s3

                    // Mid-contrast well so both dark and light cursors remain legible.
                    Rectangle {
                        Layout.preferredWidth: 68
                        Layout.preferredHeight: 68
                        radius: Metrics.rControl
                        color: Theme.mix(Theme.base, Theme.text, Theme.dark ? 0.14 : 0.08)
                        border.width: Metrics.hairline
                        border.color: Theme.separator
                        antialiasing: true

                        readonly property string previewPath: root.cursorDefaultPreview(root.currentCursor)
                        readonly property int drawnSize: Math.min(56, Math.max(16, root.currentCursorSize))

                        Image {
                            anchors.centerIn: parent
                            width: parent.drawnSize
                            height: parent.drawnSize
                            source: parent.previewPath !== "" ? "file://" + parent.previewPath : ""
                            fillMode: Image.PreserveAspectFit
                            asynchronous: true
                            smooth: true
                            visible: parent.previewPath !== "" && status === Image.Ready

                            Behavior on width {
                                Ui.Anim {
                                    duration: Motion.instant
                                }
                            }
                            Behavior on height {
                                Ui.Anim {
                                    duration: Motion.instant
                                }
                            }
                        }

                        Ui.Icon {
                            anchors.centerIn: parent
                            name: "cursor"
                            size: Math.min(40, parent.drawnSize)
                            color: Theme.textSecondary
                            visible: parent.previewPath === ""
                        }
                    }

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: Metrics.s2

                        RowLayout {
                            Layout.fillWidth: true

                            Ui.Label {
                                Layout.fillWidth: true
                                text: "Size"
                                role: "body"
                            }

                            Ui.Stepper {
                                value: root.currentCursorSize
                                minimum: 16
                                maximum: 64
                                suffix: " px"
                                onChanged: next => Sys.Appearance.set("cursor_size", next)
                            }
                        }

                        Ui.Slider {
                            Layout.fillWidth: true
                            minimum: 16
                            maximum: 64
                            step: 0.05
                            value: root.currentCursorSize
                            onCommitted: val => Sys.Appearance.set("cursor_size", Math.round(val))
                        }
                    }
                }
            }

            GridLayout {
                Layout.fillWidth: true
                columns: 2
                columnSpacing: Metrics.s2
                rowSpacing: Metrics.s2

                Repeater {
                    model: Catalog.cursorThemes

                    Ui.OptionCard {
                        id: cursorCard

                        required property string modelData
                        readonly property var previews: Sys.Appearance.cursorPreviews[modelData] || []

                        selected: root.currentCursor === modelData
                        Layout.fillWidth: true
                        implicitHeight: cursorCol.implicitHeight + Metrics.s2 * 2
                        onClicked: Sys.Appearance.set("cursor_theme", cursorCard.modelData)

                        ColumnLayout {
                            id: cursorCol
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.top: parent.top
                            anchors.margins: Metrics.s2
                            spacing: Metrics.s2

                            Rectangle {
                                Layout.fillWidth: true
                                Layout.preferredHeight: 46
                                radius: Metrics.rControl
                                color: Theme.mix(Theme.base, Theme.text, Theme.dark ? 0.14 : 0.08)
                                border.width: Metrics.hairline
                                border.color: Theme.separator
                                antialiasing: true

                                Row {
                                    anchors.centerIn: parent
                                    spacing: Metrics.s4
                                    visible: cursorCard.previews.length > 0

                                    Repeater {
                                        model: cursorCard.previews

                                        Image {
                                            required property var modelData
                                            width: 24
                                            height: 24
                                            source: "file://" + modelData.path
                                            fillMode: Image.PreserveAspectFit
                                            asynchronous: true
                                            smooth: true
                                        }
                                    }
                                }

                                Ui.Icon {
                                    anchors.centerIn: parent
                                    name: "cursor"
                                    size: Metrics.icon
                                    color: Theme.textSecondary
                                    visible: cursorCard.previews.length === 0
                                }
                            }

                            RowLayout {
                                Layout.fillWidth: true
                                Layout.leftMargin: Metrics.s1
                                Layout.rightMargin: Metrics.s1
                                spacing: Metrics.s1

                                Ui.Label {
                                    Layout.fillWidth: true
                                    text: root.formatThemeName(cursorCard.modelData)
                                    role: "callout"
                                    font.weight: cursorCard.selected ? Theme.weightMedium : Theme.weightRegular
                                    color: cursorCard.selected ? Theme.text : Theme.textSecondary
                                    elide: Text.ElideRight
                                }

                                Ui.Icon {
                                    name: "circle-check-filled"
                                    size: Metrics.iconSm
                                    color: Theme.accent
                                    visible: cursorCard.selected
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

            Ui.Label {
                text: "Icons"
                role: "section"
                Layout.leftMargin: Metrics.s3
            }

            GridLayout {
                Layout.fillWidth: true
                columns: 2
                columnSpacing: Metrics.s2
                rowSpacing: Metrics.s2

                Repeater {
                    model: Catalog.iconThemes

                    Ui.OptionCard {
                        id: iconCard

                        required property string modelData
                        readonly property var previews: Sys.Appearance.iconPreviews[modelData] || []

                        selected: root.currentIcons === modelData
                        Layout.fillWidth: true
                        implicitHeight: iconCol.implicitHeight + Metrics.s2 * 2
                        onClicked: Sys.Appearance.set("icon_theme", iconCard.modelData)

                        ColumnLayout {
                            id: iconCol
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.top: parent.top
                            anchors.margins: Metrics.s2
                            spacing: Metrics.s2

                            Rectangle {
                                Layout.fillWidth: true
                                Layout.preferredHeight: 50
                                radius: Metrics.rControl
                                color: Theme.fillTrack
                                border.width: Metrics.hairline
                                border.color: Theme.separator
                                antialiasing: true

                                Row {
                                    anchors.centerIn: parent
                                    spacing: Metrics.s3
                                    visible: iconCard.previews.length > 0

                                    Repeater {
                                        model: iconCard.previews

                                        Image {
                                            required property string modelData
                                            width: 28
                                            height: 28
                                            source: "file://" + modelData
                                            sourceSize.width: 56
                                            sourceSize.height: 56
                                            fillMode: Image.PreserveAspectFit
                                            asynchronous: true
                                            smooth: true
                                        }
                                    }
                                }

                                Ui.Icon {
                                    anchors.centerIn: parent
                                    name: "photo"
                                    size: Metrics.icon
                                    color: Theme.textSecondary
                                    visible: iconCard.previews.length === 0
                                }
                            }

                            RowLayout {
                                Layout.fillWidth: true
                                Layout.leftMargin: Metrics.s1
                                Layout.rightMargin: Metrics.s1
                                spacing: Metrics.s1

                                Ui.Label {
                                    Layout.fillWidth: true
                                    text: iconCard.modelData
                                    role: "callout"
                                    font.weight: iconCard.selected ? Theme.weightMedium : Theme.weightRegular
                                    color: iconCard.selected ? Theme.text : Theme.textSecondary
                                    elide: Text.ElideRight
                                }

                                Ui.Icon {
                                    name: "circle-check-filled"
                                    size: Metrics.iconSm
                                    color: Theme.accent
                                    visible: iconCard.selected
                                }
                            }
                        }
                    }
                }
            }
        }
}
