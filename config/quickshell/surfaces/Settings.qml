import QtQuick
import QtQuick.Layouts
import qs
import qs.ui as Ui
import qs.services as Sys

// One surface, one sidebar, one content column.
Item {
    id: root

    required property ShellState state

    anchors.fill: parent
    visible: state.isOpen("settings") || panel.opacity > 0.001

    readonly property var sections: [
        {
            title: "System",
            items: [
                { id: "Network", label: "Network", icon: "wifi", shown: true },
                { id: "Bluetooth", label: "Bluetooth", icon: "bluetooth-on", shown: Sys.Bluetooth.available },
                { id: "Sound", label: "Sound", icon: "volume-high", shown: true },
                { id: "Display", label: "Displays", icon: "monitor", shown: true },
                { id: "Notifications", label: "Notifications", icon: "bell", shown: true },
                { id: "Diagnostics", label: "Diagnostics", icon: "stethoscope", shown: true },
                { id: "Power", label: "Battery & Power", icon: "bolt", shown: Sys.Host.battery || Sys.Host.profileSwitching || Sys.Host.heater }
            ]
        },
        {
            title: "Appearance",
            items: [
                { id: "Theme", label: "Theme", icon: "palette", shown: true },
                { id: "Wallpaper", label: "Wallpaper", icon: "photo", shown: true },
                { id: "Typography", label: "Typography", icon: "typography", shown: true },
                { id: "Pointer", label: "Pointer & Icons", icon: "cursor", shown: true }
            ]
        },
        {
            title: "Desktop",
            items: [
                { id: "Window", label: "Windows", icon: "layout", shown: true },
                { id: "ScreenTime", label: "Screen Time", icon: "hourglass", shown: true },
                { id: "Security", label: "Authentication", icon: "shield-lock", shown: Sys.Host.fingerprint || Sys.Host.face }
            ]
        }
    ]

    Ui.Surface {
        id: panel

        anchors.centerIn: parent
        width: Math.min(860, parent.width - Metrics.s8 * 2)
        height: Math.min(620, parent.height - Metrics.detachment - Metrics.s8)
        radius: Metrics.rPanel
        elevation: 48

        Ui.Spring {
            id: emergeSpring
            to: root.state.isOpen("settings") ? 1 : Motion.emergeScale
            epsilon: 0.0005
            omega: Motion.springFrequency
            zeta: 0.90
        }

        Ui.Spring {
            id: liftSpring
            to: root.state.isOpen("settings") ? 0 : 10
            epsilon: 0.1
            omega: Motion.springFrequency
            zeta: 0.90
        }

        opacity: root.state.isOpen("settings") ? 1 : 0
        flatten: emergeSpring.running || liftSpring.running
        transform: [
            Scale {
                xScale: emergeSpring.value
                yScale: emergeSpring.value
                origin.x: panel.width / 2
                origin.y: panel.height / 2
            },
            Translate {
                y: liftSpring.value
            }
        ]

        Ui.Reveal on opacity {
            shownValue: 1
            enterDuration: 180
            exitDuration: 140
            enterCurve: Motion.standard
            exitCurve: Motion.exit
        }

        RowLayout {
            anchors.fill: parent
            spacing: 0

            // ── Sidebar ────────────────────────────────────────────────────
            Item {
                Layout.preferredWidth: 216
                Layout.fillHeight: true

                Item {
                    anchors.fill: parent
                    anchors.topMargin: Metrics.hairline
                    anchors.bottomMargin: Metrics.hairline
                    anchors.leftMargin: Metrics.hairline
                    clip: true

                    Rectangle {
                        width: parent.width + Metrics.rPanel
                        height: parent.height
                        radius: Metrics.rPanel - 1
                        color: Theme.sidebarTint
                        antialiasing: true

                        Behavior on color {
                            Ui.Tint {
                                duration: Motion.quick
                            }
                        }
                    }
                }

                Ui.Scroll {
                    anchors.fill: parent
                    anchors.margins: Metrics.s2 + 2
                    anchors.topMargin: Metrics.s4
                    anchors.bottomMargin: Metrics.s3
                    contentHeight: navStage.height
                    indicator: false

                    Item {
                        id: navStage
                        width: parent.width
                        height: nav.implicitHeight

                        Rectangle {
                            id: navPill

                            property real targetY: 0
                            property bool placed: false

                            Ui.Spring {
                                id: navYSpring
                                to: navPill.targetY
                                animate: navPill.placed
                                omega: Motion.springSnappyFrequency
                                zeta: Motion.springSnappyDamping
                            }

                            x: 0
                            y: navYSpring.value
                            width: nav.width
                            height: 32
                            radius: Metrics.rControl
                            color: Theme.fillActive
                            antialiasing: true
                            visible: navPill.placed
                        }

                        ColumnLayout {
                            id: nav
                            width: parent.width
                            spacing: Metrics.s3

                            Repeater {
                                model: root.sections

                                ColumnLayout {
                                    required property var modelData
                                    Layout.fillWidth: true
                                    spacing: 2

                                    Ui.Label {
                                        text: parent.modelData.title
                                        role: "section"
                                        Layout.leftMargin: Metrics.s2 + 2
                                        Layout.bottomMargin: 2
                                    }

                                    Repeater {
                                        model: parent.modelData.items

                                        Ui.Pressable {
                                            id: navRow

                                            required property var modelData
                                            readonly property bool chosen: root.state.pane === modelData.id

                                            function reportPos() {
                                                if (!chosen)
                                                    return;
                                                const pt = mapToItem(navStage, 0, 0);
                                                navPill.targetY = pt.y;
                                                if (!navPill.placed)
                                                    Qt.callLater(() => navPill.placed = true);
                                            }

                                            onChosenChanged: reportPos()
                                            onYChanged: reportPos()
                                            Component.onCompleted: Qt.callLater(reportPos)

                                            Layout.fillWidth: true
                                            implicitHeight: 32
                                            visible: modelData.shown
                                            radius: Metrics.rControl
                                            showFill: !chosen
                                            pressScale: 0.98
                                            onClicked: root.state.pane = modelData.id

                                            RowLayout {
                                                anchors.fill: parent
                                                anchors.leftMargin: Metrics.s2
                                                anchors.rightMargin: Metrics.s2
                                                spacing: Metrics.s2 + 2

                                                Rectangle {
                                                    Layout.preferredWidth: 22
                                                    Layout.preferredHeight: 22
                                                    radius: 6
                                                    color: navRow.chosen ? Theme.accent : Theme.fillTrack
                                                    antialiasing: true

                                                    Behavior on color {
                                                        Ui.Tint {}
                                                    }

                                                    Ui.Icon {
                                                        anchors.centerIn: parent
                                                        name: navRow.modelData.icon
                                                        size: 14
                                                        color: navRow.chosen ? Theme.onAccent : Theme.textSecondary
                                                    }
                                                }

                                                Ui.Label {
                                                    Layout.fillWidth: true
                                                    text: navRow.modelData.label
                                                    role: "callout"
                                                    font.weight: navRow.chosen ? Theme.weightMedium : Theme.weightRegular
                                                    color: navRow.chosen ? Theme.text : Theme.textSecondary
                                                    elide: Text.ElideRight
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                Rectangle {
                    anchors.right: parent.right
                    anchors.top: parent.top
                    anchors.bottom: parent.bottom
                    width: Metrics.hairline
                    color: Theme.separator
                }
            }

            // ── Content ────────────────────────────────────────────────────
            ColumnLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 0

                Item {
                    Layout.fillWidth: true
                    Layout.preferredHeight: 52

                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: Metrics.s5
                        anchors.rightMargin: Metrics.s4
                        spacing: Metrics.s3

                        Ui.Label {
                            text: root.paneTitle
                            role: "title"
                            Layout.fillWidth: true
                        }

                        Ui.IconButton {
                            name: "close"
                            radius: Metrics.rPill
                            onClicked: root.state.close()
                        }
                    }

                    Rectangle {
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.bottom: parent.bottom
                        height: Metrics.hairline
                        color: Theme.separator
                        opacity: (pane.item?.contentY ?? 0) > 2 ? 1 : 0

                        Behavior on opacity {
                            Ui.Anim {
                                duration: Motion.instant
                            }
                        }
                    }
                }

                Item {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true

                    Loader {
                        id: pane

                        active: root.visible
                        anchors.fill: parent
                        anchors.leftMargin: Metrics.s5
                        anchors.rightMargin: Metrics.s5
                        anchors.topMargin: Metrics.s3
                        anchors.bottomMargin: Metrics.s5
                        asynchronous: false
                        source: Qt.resolvedUrl("settings/" + root.state.pane + "Pane.qml")

                        property real slideY: 0
                        transform: Translate {
                            y: pane.slideY
                        }

                        onLoaded: paneSettle.restart()

                        ParallelAnimation {
                            id: paneSettle

                            Ui.Anim {
                                target: pane
                                property: "opacity"
                                from: 0
                                to: 1
                                duration: 170
                                easing.bezierCurve: Motion.standard
                            }
                            Ui.Anim {
                                target: pane
                                property: "slideY"
                                from: 8
                                to: 0
                                duration: 220
                                easing.bezierCurve: Motion.enter
                            }
                        }
                    }
                }
            }
        }
    }

    readonly property string paneTitle: {
        for (let s = 0; s < sections.length; s++) {
            for (let i = 0; i < sections[s].items.length; i++) {
                if (sections[s].items[i].id === state.pane)
                    return sections[s].items[i].label;
            }
        }
        return "Settings";
    }
}
