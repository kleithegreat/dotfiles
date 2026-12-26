import QtQuick
import QtQuick.Layouts
import Quickshell.Services.Notifications
import qs
import qs.ui as Ui

// Shared notification interior for both floating banners and Notification Center cards.
Item {
    id: root

    property var record: null
    property string age: ""
    property bool bannerMode: false
    property int stackBadge: 0
    property bool expanded: false
    property int dwell: 0
    property int remaining: 0
    property bool paused: false
    property bool closing: false
    property color badgeCutout: Theme.raised
    property real cornerRadius: Metrics.rCard
    readonly property bool cardHovered: hover.hovered

    signal dismissed
    signal activated
    signal expandToggled
    signal actionInvoked(string identifier)

    readonly property int _padV: Metrics.s3
    readonly property bool isCritical: (record?.urgency ?? NotificationUrgency.Normal) === NotificationUrgency.Critical
    readonly property bool hasImage: (record?.image ?? "") !== ""
    readonly property bool hasAppIcon: (record?.appIcon ?? "") !== ""
    readonly property bool hasDefault: !!(record?.hasDefaultAction)
    readonly property var actions: record?.actions ?? []
    readonly property real progress: record?.progress ?? -1
    readonly property bool truncated: summaryLabel.truncated || bodyLabel.truncated
    readonly property bool showDwellBar: bannerMode && dwell > 0 && !isCritical && !closing

    implicitHeight: bodyColumn.implicitHeight + _padV * 2 + (showDwellBar ? 2 : 0)

    function _syncDwell() {
        if (!root.showDwellBar || root.dwell <= 0) {
            dwellAnim.stop();
            return;
        }
        const frac = Math.max(0, Math.min(1, root.remaining / root.dwell));
        dwellAnim.stop();
        progressBar.fraction = frac;
        if (!root.paused && root.remaining > 0) {
            dwellAnim.from = frac;
            dwellAnim.to = 0;
            dwellAnim.duration = root.remaining;
            dwellAnim.start();
        }
    }

    Component.onCompleted: _syncDwell()
    onShowDwellBarChanged: _syncDwell()
    onPausedChanged: _syncDwell()
    onRemainingChanged: _syncDwell()
    onDwellChanged: _syncDwell()

    HoverHandler {
        id: hover
    }

    Rectangle {
        anchors.fill: parent
        radius: root.cornerRadius
        color: hover.hovered ? Theme.fillHover : "transparent"
        antialiasing: true

        Behavior on color {
            Ui.Tint {}
        }
    }

    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        cursorShape: (root.stackBadge > 1 || root.hasDefault || root.truncated || root.expanded || root.bannerMode) ? Qt.PointingHandCursor : Qt.ArrowCursor

        onClicked: mouse => {
            if (mouse.button === Qt.RightButton) {
                root.dismissed();
                return;
            }
            if (root.stackBadge > 1 || root.hasDefault)
                root.activated();
            else if (root.truncated || root.expanded)
                root.expandToggled();
            else if (root.bannerMode)
                root.dismissed();
        }
    }

    Rectangle {
        x: 4
        y: Metrics.s2 + 2
        width: 3
        height: Math.max(0, parent.height - (Metrics.s2 + 2) * 2)
        radius: 1.5
        color: Theme.critical
        visible: root.isCritical
        antialiasing: true
    }

    ColumnLayout {
        id: bodyColumn
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.leftMargin: root.isCritical ? Metrics.s3 + 5 : Metrics.s3
        anchors.rightMargin: Metrics.s3
        anchors.topMargin: root._padV
        spacing: Metrics.s2

        RowLayout {
            Layout.fillWidth: true
            spacing: Metrics.s3

            Item {
                Layout.preferredWidth: 40
                Layout.preferredHeight: 40
                Layout.alignment: Qt.AlignTop
                Layout.topMargin: 1
                visible: root.hasImage

                Ui.Thumbnail {
                    anchors.fill: parent
                    radius: Metrics.rControl
                    cache: false
                    source: root.record?.image ?? ""
                    fallback: "bell"
                }

                Rectangle {
                    x: parent.width - 15
                    y: parent.height - 15
                    width: 18
                    height: 18
                    radius: 5
                    color: root.badgeCutout
                    visible: root.hasAppIcon
                    antialiasing: true

                    Ui.AppIcon {
                        anchors.centerIn: parent
                        size: 14
                        iconName: root.record?.appIcon ?? ""
                        label: root.record?.appName ?? ""
                    }
                }
            }

            Ui.AppIcon {
                Layout.alignment: Qt.AlignTop
                Layout.topMargin: 1
                size: 32
                iconName: root.record?.appIcon ?? ""
                label: root.record?.appName ?? ""
                visible: !root.hasImage
            }

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 2

                RowLayout {
                    Layout.fillWidth: true
                    spacing: Metrics.s1 + 2

                    Ui.Label {
                        text: root.record?.appName ?? "Notification"
                        role: "caption"
                        font.weight: Theme.weightMedium
                        color: root.isCritical ? Theme.critical : Theme.textTertiary
                        elide: Text.ElideRight
                        Layout.maximumWidth: 180
                    }

                    Rectangle {
                        implicitWidth: 5
                        implicitHeight: 5
                        radius: 2.5
                        color: Theme.critical
                        visible: root.isCritical
                        antialiasing: true
                    }

                    Rectangle {
                        visible: root.stackBadge > 1
                        radius: Metrics.rPill
                        color: Theme.fillTrack
                        implicitHeight: 16
                        implicitWidth: stackCountLabel.implicitWidth + 10
                        antialiasing: true

                        Ui.Label {
                            id: stackCountLabel
                            anchors.centerIn: parent
                            text: "+" + (root.stackBadge - 1)
                            role: "caption"
                            numeric: true
                            font.pixelSize: Theme.sizeMicro
                            font.weight: Theme.weightMedium
                            color: Theme.textSecondary
                        }
                    }

                    Item {
                        Layout.fillWidth: true
                    }

                    Item {
                        implicitWidth: Math.max(20, ageLabel.visible ? ageLabel.implicitWidth : 0)
                        implicitHeight: 20

                        Ui.Label {
                            id: ageLabel
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            text: root.age
                            role: "caption"
                            numeric: true
                            color: Theme.textQuaternary
                            visible: root.age !== ""
                            opacity: hover.hovered ? 0 : 1

                            Behavior on opacity {
                                Ui.Anim {
                                    duration: Motion.instant
                                }
                            }
                        }

                        Ui.IconButton {
                            id: closeBtn
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            name: "close"
                            size: 20
                            iconSize: 13
                            radius: 5
                            iconColor: closeBtn.hovered ? Theme.text : Theme.textTertiary
                            opacity: hover.hovered ? 1 : 0
                            enabled: hover.hovered
                            onClicked: root.dismissed()

                            Behavior on opacity {
                                Ui.Anim {
                                    duration: Motion.instant
                                }
                            }
                        }
                    }
                }

                Ui.Label {
                    id: summaryLabel
                    Layout.fillWidth: true
                    text: root.record?.summary ?? ""
                    role: "body"
                    font.weight: Theme.weightMedium
                    wrapMode: Text.WordWrap
                    maximumLineCount: root.expanded ? 6 : 2
                    elide: Text.ElideRight
                    visible: text !== ""
                }

                Ui.Label {
                    id: bodyLabel
                    Layout.fillWidth: true
                    text: root.record?.body ?? ""
                    role: "callout"
                    wrapMode: Text.WordWrap
                    maximumLineCount: root.expanded ? 12 : (root.bannerMode ? 3 : 4)
                    elide: Text.ElideRight
                    visible: text !== ""
                }

                Ui.Pressable {
                    visible: root.stackBadge <= 1 && (root.truncated || root.expanded)
                    showFill: false
                    pressScale: 0.98
                    implicitWidth: expandLabel.implicitWidth
                    implicitHeight: expandLabel.implicitHeight + 2
                    onClicked: root.expandToggled()

                    Ui.Label {
                        id: expandLabel
                        anchors.verticalCenter: parent.verticalCenter
                        text: root.expanded ? "Show less" : "Show more"
                        role: "caption"
                        font.weight: Theme.weightMedium
                        color: Theme.accent
                    }
                }
            }
        }

        Ui.Meter {
            Layout.fillWidth: true
            visible: root.progress >= 0
            fraction: Math.max(0, root.progress)
            fill: root.isCritical ? Theme.critical : Theme.accent
        }

        RowLayout {
            Layout.fillWidth: true
            spacing: Metrics.s1 + 2
            visible: root.stackBadge <= 1 && root.actions.length > 0 && root.actions.length <= 3

            Repeater {
                model: root.actions.length <= 3 ? root.actions.length : 0

                Ui.Pressable {
                    id: actionBtn

                    required property int index
                    readonly property var actionItem: root.actions[actionBtn.index] ?? null

                    Layout.fillWidth: true
                    implicitHeight: Metrics.controlHeight
                    radius: Metrics.rControl
                    showFill: false
                    onClicked: {
                        if (actionBtn.actionItem)
                            root.actionInvoked(actionBtn.actionItem.identifier);
                    }

                    Rectangle {
                        anchors.fill: parent
                        radius: actionBtn.radius
                        color: actionBtn.pressed ? Theme.fillPress : actionBtn.hovered ? Theme.fillActive : Theme.fillTrack
                        antialiasing: true

                        Behavior on color {
                            Ui.Tint {}
                        }
                    }

                    Ui.Label {
                        anchors.centerIn: parent
                        width: Math.min(implicitWidth, Math.max(0, parent.width - Metrics.s2 * 2))
                        horizontalAlignment: Text.AlignHCenter
                        text: actionBtn.actionItem?.text ?? ""
                        role: "callout"
                        font.weight: Theme.weightMedium
                        color: Theme.text
                        elide: Text.ElideRight
                    }
                }
            }
        }

        Flow {
            Layout.fillWidth: true
            spacing: Metrics.s1 + 2
            visible: root.stackBadge <= 1 && root.actions.length > 3

            Repeater {
                model: root.actions.length > 3 ? root.actions.length : 0

                Ui.Pressable {
                    id: chipBtn

                    required property int index
                    readonly property var actionItem: root.actions[chipBtn.index] ?? null

                    implicitWidth: chipLabel.implicitWidth + Metrics.s3 * 2
                    implicitHeight: Metrics.controlHeight
                    radius: Metrics.rControl
                    showFill: false
                    onClicked: {
                        if (chipBtn.actionItem)
                            root.actionInvoked(chipBtn.actionItem.identifier);
                    }

                    Rectangle {
                        anchors.fill: parent
                        radius: chipBtn.radius
                        color: chipBtn.pressed ? Theme.fillPress : chipBtn.hovered ? Theme.fillActive : Theme.fillTrack
                        antialiasing: true

                        Behavior on color {
                            Ui.Tint {}
                        }
                    }

                    Ui.Label {
                        id: chipLabel
                        anchors.centerIn: parent
                        text: chipBtn.actionItem?.text ?? ""
                        role: "callout"
                        font.weight: Theme.weightMedium
                        color: Theme.text
                        elide: Text.ElideRight
                    }
                }
            }
        }
    }

    Item {
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.leftMargin: root.cornerRadius
        anchors.rightMargin: root.cornerRadius
        height: 2
        visible: root.showDwellBar

        Rectangle {
            id: progressBar

            property real fraction: 1

            width: parent.width * Math.max(0, Math.min(1, progressBar.fraction))
            height: 2
            radius: 1
            color: root.paused ? Theme.accent : Theme.withAlpha(Theme.textQuaternary, 0.5)
            antialiasing: true

            Behavior on color {
                Ui.Tint {}
            }
        }

        NumberAnimation {
            id: dwellAnim
            target: progressBar
            property: "fraction"
            to: 0
            easing.type: Easing.Linear
        }
    }
}
