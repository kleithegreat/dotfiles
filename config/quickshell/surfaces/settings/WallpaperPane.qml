import QtQuick
import QtQuick.Layouts
import qs
import qs.ui as Ui
import qs.services as Sys

Ui.Pane {
    id: root

    readonly property string current: Sys.Appearance.value("wallpaper", "")

    Component.onCompleted: Sys.Appearance.ensureWallpapers(true)
    readonly property var currentEntry: {
        for (let i = 0; i < Sys.Appearance.wallpapers.length; i++) {
            if (Sys.Appearance.wallpapers[i].path === current)
                return Sys.Appearance.wallpapers[i];
        }
        return null;
    }
    readonly property string currentLabel: {
        const raw = currentEntry ? currentEntry.name : current.split("/").pop();
        if (!raw)
            return "None selected";
        return raw.replace(/\.[^.]+$/, "").replace(/[-_]+/g, " ");
    }

    Ui.Card {
        Layout.fillWidth: true
        implicitHeight: hero.implicitHeight + Metrics.s3 * 2

            RowLayout {
                id: hero
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.top: parent.top
                anchors.margins: Metrics.s3
                spacing: Metrics.s4

                Ui.Thumbnail {
                    Layout.preferredWidth: 128
                    Layout.preferredHeight: 80
                    radius: Metrics.rControl
                    maxSourceWidth: 320
                    source: root.currentEntry ? "file://" + (root.currentEntry.preview_path || root.currentEntry.path) : (root.current !== "" ? "file://" + root.current : "")
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: Metrics.s2

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 1

                        Ui.Label {
                            text: "Current Wallpaper"
                            role: "section"
                        }

                        Ui.Label {
                            Layout.fillWidth: true
                            text: root.currentLabel
                            role: "headline"
                            elide: Text.ElideRight
                        }
                    }

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: Metrics.s2

                        Ui.Label {
                            Layout.fillWidth: true
                            text: "Tint to color scheme"
                            role: "callout"
                            color: Theme.textSecondary
                        }

                        Ui.Toggle {
                            checked: String(Sys.Appearance.value("filter_wallpaper", false)) === "true"
                            onToggled: on => Sys.Appearance.set("filter_wallpaper", on)
                        }
                    }

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: Metrics.s2

                        Ui.Label {
                            Layout.fillWidth: true
                            text: "Dither"
                            role: "callout"
                            color: Theme.textSecondary
                        }

                        Ui.Segmented {
                            options: [
                                { label: "Off", value: "off" },
                                { label: "Bayer", value: "bayer" },
                                { label: "Halftone", value: "halftone" }
                            ]
                            current: String(Sys.Appearance.value("dither_wallpaper", "off"))
                            onPicked: value => Sys.Appearance.set("dither_wallpaper", value)
                        }
                    }
                }
            }
        }

        GridLayout {
            Layout.fillWidth: true
            columns: 3
            columnSpacing: Metrics.s2
            rowSpacing: Metrics.s2

            Repeater {
                model: Sys.Appearance.wallpapers

                Ui.OptionCard {
                    id: option

                    required property var modelData
                    readonly property string path: option.modelData.path
                    // The 640x400 preview, or the original (up to 35 MB) when it failed.
                    readonly property string thumbnail: option.modelData.preview_path || option.modelData.path

                    selected: root.current === option.path
                    showBackground: false
                    Layout.fillWidth: true
                    Layout.preferredHeight: Math.round(width * 10 / 16)
                    onClicked: Sys.Appearance.set("wallpaper", option.path)

                    Ui.Thumbnail {
                        anchors.fill: parent
                        source: "file://" + option.thumbnail
                        radius: Metrics.rCard
                        maxSourceWidth: 480
                    }

                    Rectangle {
                        z: 11
                        anchors.right: parent.right
                        anchors.bottom: parent.bottom
                        anchors.margins: Metrics.s2
                        width: 20
                        height: 20
                        radius: 10
                        color: Theme.onAccent
                        visible: option.selected
                        antialiasing: true

                        Ui.Icon {
                            anchors.centerIn: parent
                            name: "circle-check-filled"
                            size: 20
                            color: Theme.accent
                        }
                    }
                }
            }
        }
}
