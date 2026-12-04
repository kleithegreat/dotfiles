import QtQuick
import QtQuick.Layouts
import Quickshell.Io
import qs

// Visual scheme card with mini surface preview and large palette strip.
Pressable {
    id: root

    property string scheme: ""
    property string source: ""
    property bool selected: false

    property var colors: ({})
    property string appearance: ""

    readonly property string polarity: appearance !== "" ? appearance : (colors.bg ? (Theme.luminance(Qt.color(colors.bg)) < 0.28 ? "dark" : "light") : "")

    readonly property string displayName: {
        if (scheme === "")
            return "";
        return scheme.split(/[-_]+/).filter(p => p !== "").map(word => {
            if (word === "rose")
                return "Rosé";
            return word.charAt(0).toUpperCase() + word.slice(1);
        }).join(" ");
    }

    implicitHeight: 112
    radius: Metrics.rCard
    showFill: false
    pressScale: 0.98

    FileView {
        path: root.source
        onLoaded: {
            try {
                const parsed = JSON.parse(this.text());
                root.colors = parsed.colors || {};
                root.appearance = parsed.appearance || "";
            } catch (e) {
                root.colors = ({});
                root.appearance = "";
            }
        }
    }

    function tone(key, fallback) {
        return root.colors[key] ? root.colors[key] : fallback;
    }

    Rectangle {
        anchors.fill: parent
        radius: parent.radius
        antialiasing: true
        color: root.selected ? Theme.accentSurface : Theme.raised
        border.width: root.selected ? 2 : Metrics.hairline
        border.color: root.selected ? Theme.accent : Theme.separator

        Behavior on border.color {
            Tint {
                duration: Motion.quick
            }
        }
        Behavior on color {
            Tint {
                duration: Motion.quick
            }
        }
    }

    // Mini surface preview inside the card's upper well.
    Rectangle {
        id: preview
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.margins: Metrics.s1 + 2
        height: 68
        radius: Metrics.rControl
        color: root.tone("bg", "#282828")
        border.width: Metrics.hairline
        border.color: Theme.withAlpha(root.tone("fg", "#ebdbb2"), 0.14)
        antialiasing: true

        // Top mini chrome hint
        RowLayout {
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: Metrics.s2
            spacing: 4

            Repeater {
                model: [root.tone("red", "#cc241d"), root.tone("yellow", "#d79921"), root.tone("green", "#98971a")]

                Rectangle {
                    required property var modelData
                    Layout.preferredWidth: 6
                    Layout.preferredHeight: 6
                    radius: 3
                    color: modelData
                    antialiasing: true
                }
            }

            Rectangle {
                Layout.fillWidth: true
                Layout.leftMargin: Metrics.s1
                Layout.preferredHeight: 6
                radius: 3
                color: root.tone("bg1", "#3c3836")
            }

            Rectangle {
                Layout.preferredWidth: 22
                Layout.preferredHeight: 8
                radius: 4
                color: root.tone("accent", "#458588")
            }
        }

        // Generous contiguous palette strip
        Rectangle {
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.margins: Metrics.s2
            height: 24
            radius: 5
            clip: true
            color: "transparent"

            Row {
                anchors.fill: parent
                spacing: 0

                Repeater {
                    model: [
                        root.tone("accent", "#458588"),
                        root.tone("red", "#cc241d"),
                        root.tone("orange", "#d65d0e"),
                        root.tone("yellow", "#d79921"),
                        root.tone("green", "#98971a"),
                        root.tone("cyan", "#689d6a"),
                        root.tone("purple", "#b16286")
                    ]

                    Rectangle {
                        required property var modelData
                        width: parent.width / 7
                        height: parent.height
                        color: modelData
                    }
                }
            }

            Rectangle {
                anchors.fill: parent
                radius: parent.radius
                color: "transparent"
                border.width: Metrics.hairline
                border.color: Theme.withAlpha(root.tone("fg", "#ebdbb2"), 0.12)
                antialiasing: true
            }
        }
    }

    RowLayout {
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: preview.bottom
        anchors.bottom: parent.bottom
        anchors.leftMargin: Metrics.s2 + 2
        anchors.rightMargin: Metrics.s2 + 2
        spacing: Metrics.s1

        Label {
            Layout.fillWidth: true
            text: root.displayName
            role: "callout"
            font.weight: root.selected ? Theme.weightMedium : Theme.weightRegular
            color: root.selected ? Theme.text : Theme.textSecondary
            elide: Text.ElideRight
        }

        Label {
            text: root.polarity === "light" ? "Light" : root.polarity === "dark" ? "Dark" : ""
            role: "caption"
            color: Theme.textQuaternary
            visible: text !== "" && !root.selected
        }

        Icon {
            name: "circle-check-filled"
            size: Metrics.iconSm
            color: Theme.accent
            visible: root.selected
        }
    }

    Rectangle {
        anchors.fill: parent
        radius: parent.radius
        color: root.pressed ? Theme.fillPress : root.hovered ? Theme.fillHover : "transparent"
        antialiasing: true

        Behavior on color {
            Tint {}
        }
    }
}
