import QtQuick
import QtQuick.Layouts
import qs
import qs.ui as Ui
import qs.services as Sys

Ui.Pane {
    id: root

    readonly property bool blurOn: String(Sys.Appearance.value("hypr_blur_enabled", false)) === "true"

    Ui.Group {
        title: "Layout"

        Repeater {
            model: [
                { key: "hypr_gaps_in", label: "Inner gaps", min: 0, max: 40, def: 4 },
                { key: "hypr_gaps_out", label: "Outer gaps", min: 0, max: 60, def: 6 },
                { key: "hypr_border_size", label: "Border width", min: 0, max: 8, def: 0 },
                { key: "hypr_rounding", label: "Corner radius", min: 0, max: 24, def: 8 }
            ]

            ColumnLayout {
                id: layoutRow
                required property var modelData
                required property int index
                Layout.fillWidth: true
                spacing: 0

                Ui.Divider {
                    inset: Metrics.rowInset
                    visible: layoutRow.index > 0
                }

                Ui.ListRow {
                    title: layoutRow.modelData.label
                    interactive: false

                    Ui.Stepper {
                        anchors.verticalCenter: parent.verticalCenter
                        value: Sys.Appearance.value(layoutRow.modelData.key, layoutRow.modelData.def)
                        minimum: layoutRow.modelData.min
                        maximum: layoutRow.modelData.max
                        suffix: " px"
                        onChanged: next => Sys.Appearance.set(layoutRow.modelData.key, next)
                    }
                }
            }
        }
    }

    Ui.Group {
        title: "Blur"

        Ui.ListRow {
            title: "Background blur"
            subtitle: Sys.Compositor.blurEnabled ? "Active" : "Off"
            interactive: false

            Ui.Toggle {
                anchors.verticalCenter: parent.verticalCenter
                checked: root.blurOn
                onToggled: on => Sys.Appearance.set("hypr_blur_enabled", on)
            }
        }

        Ui.Disclosure {
            open: root.blurOn

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 0

                Repeater {
                    model: [
                        { key: "hypr_blur_size", label: "Radius", max: 20, def: 8 },
                        { key: "hypr_blur_passes", label: "Passes", max: 5, def: 3 }
                    ]

                    ColumnLayout {
                        id: blurRow
                        required property var modelData
                        Layout.fillWidth: true
                        spacing: 0

                        Ui.Divider {
                            inset: Metrics.rowInset
                        }

                        Ui.ListRow {
                            title: blurRow.modelData.label
                            interactive: false

                            Ui.Stepper {
                                anchors.verticalCenter: parent.verticalCenter
                                value: Sys.Appearance.value(blurRow.modelData.key, blurRow.modelData.def)
                                minimum: 1
                                maximum: blurRow.modelData.max
                                onChanged: next => Sys.Appearance.set(blurRow.modelData.key, next)
                            }
                        }
                    }
                }
            }
        }
    }

    Ui.Group {
        title: "Session"

        Ui.ListRow {
            title: "Restore windows at login"
            subtitle: Sys.SessionRestore.automatic ? "Automatic" : "On demand"
            interactive: false

            Ui.Toggle {
                anchors.verticalCenter: parent.verticalCenter
                checked: Sys.SessionRestore.automatic
                pending: Sys.SessionRestore.busy
                onToggled: on => Sys.SessionRestore.setAutomatic(on)
            }
        }
    }

    Ui.Group {
        title: "Motion"

        Ui.ListRow {
            title: "Window animations"
            interactive: false

            Ui.Toggle {
                anchors.verticalCenter: parent.verticalCenter
                checked: String(Sys.Appearance.value("hypr_animations_enabled", true)) === "true"
                onToggled: on => Sys.Appearance.set("hypr_animations_enabled", on)
            }
        }
    }
}
