import QtQuick
import QtQuick.Layouts
import qs
import qs.ui as Ui
import qs.services as Sys

Drawer {
    id: root

    required property ShellState state

    property var expandedGroups: ({})
    property var expandedEntries: ({})

    shown: state.isOpen("notifications")
    panelWidth: 368
    panelHeight: Math.min(560, header.implicitHeight + (dndStrip.visible ? dndStrip.implicitHeight + Metrics.s2 : 0) + Metrics.s3 + (Sys.Notifications.historyCount > 0 ? contentColumn.implicitHeight : 124) + Metrics.panelInset * 2)

    onShownChanged: {
        Sys.Notifications.drawerOpen = shown;
        if (shown) {
            expandedGroups = ({});
            expandedEntries = ({});
            list.contentY = 0;
        }
    }

    Component.onDestruction: {
        if (shown)
            Sys.Notifications.drawerOpen = false;
    }

    function setGroupExpanded(appKey, value) {
        const next = Object.assign({}, expandedGroups);
        if (value)
            next[appKey] = true;
        else
            delete next[appKey];
        expandedGroups = next;
    }

    function setEntryExpanded(entryId, value) {
        const next = Object.assign({}, expandedEntries);
        if (value)
            next[entryId] = true;
        else
            delete next[entryId];
        expandedEntries = next;
    }

    function isEntryExpanded(entryId) {
        return !!expandedEntries[entryId];
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: Metrics.s3

        RowLayout {
            id: header
            Layout.fillWidth: true
            spacing: Metrics.s2

            Ui.Label {
                text: "Notifications"
                role: "headline"
            }

            Rectangle {
                visible: Sys.Notifications.historyCount > 0
                radius: Metrics.rPill
                color: Theme.fillTrack
                implicitHeight: 20
                implicitWidth: Math.max(20, countLabel.implicitWidth + 12)
                antialiasing: true

                Ui.Label {
                    id: countLabel
                    anchors.centerIn: parent
                    text: Sys.Notifications.historyCount
                    role: "caption"
                    numeric: true
                    font.weight: Theme.weightMedium
                    color: Theme.textSecondary
                }
            }

            Item {
                Layout.fillWidth: true
            }

            Ui.IconButton {
                name: Sys.Notifications.dnd ? "bell-off" : "bell"
                iconColor: Sys.Notifications.dnd ? Theme.accent : Theme.textTertiary
                active: Sys.Notifications.dnd
                onClicked: Sys.Notifications.toggleDnd()
            }

            Ui.Button {
                text: "Clear"
                visible: Sys.Notifications.historyCount > 0
                onClicked: Sys.Notifications.clearHistory()
            }
        }

        Rectangle {
            id: dndStrip
            Layout.fillWidth: true
            implicitHeight: 30
            radius: Metrics.rControl
            color: Theme.accentSoft
            visible: Sys.Notifications.dnd && Sys.Notifications.historyCount > 0
            antialiasing: true

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: Metrics.s2
                anchors.rightMargin: Metrics.s2
                spacing: Metrics.s2

                Ui.Icon {
                    name: "bell-off"
                    size: 14
                    color: Theme.accent
                }

                Ui.Label {
                    text: "Do Not Disturb is on"
                    role: "caption"
                    font.weight: Theme.weightMedium
                    color: Theme.accent
                }

                Item {
                    Layout.fillWidth: true
                }

                Ui.Pressable {
                    showFill: false
                    pressScale: 0.96
                    implicitWidth: turnOffLabel.implicitWidth + Metrics.s1 * 2
                    implicitHeight: 22
                    onClicked: Sys.Notifications.toggleDnd()

                    Ui.Label {
                        id: turnOffLabel
                        anchors.centerIn: parent
                        text: "Turn off"
                        role: "caption"
                        font.weight: Theme.weightSemi
                        color: Theme.accent
                    }
                }
            }
        }

        Ui.Scroll {
            id: list
            Layout.fillWidth: true
            Layout.fillHeight: true
            contentHeight: contentColumn.implicitHeight
            visible: Sys.Notifications.historyCount > 0

            ColumnLayout {
                id: contentColumn
                width: list.width
                spacing: Metrics.s2

                Repeater {
                    model: Sys.Notifications.groups.length

                    ColumnLayout {
                        id: groupDelegate

                        required property int index
                        readonly property var group: Sys.Notifications.groups[groupDelegate.index] ?? null
                        readonly property var entryIds: group ? group.entryIds : []
                        readonly property int count: entryIds.length
                        readonly property bool multi: count > 1
                        readonly property bool isExpanded: multi && group !== null && !!root.expandedGroups[group.appKey]

                        Layout.fillWidth: true
                        spacing: Metrics.s1 + 2

                        // Collapsed stack: top card with up to two peeking cards behind it.
                        Item {
                            id: stackWrap

                            readonly property int bottomExtra: groupDelegate.count >= 3 ? 10 : groupDelegate.count === 2 ? 5 : 0
                            readonly property int topId: groupDelegate.count > 0 ? groupDelegate.entryIds[0] : -1

                            Layout.fillWidth: true
                            implicitHeight: topCard.implicitHeight + stackWrap.bottomExtra
                            visible: !groupDelegate.isExpanded && groupDelegate.count > 0

                            Ui.Card {
                                x: 12
                                y: 10
                                width: Math.max(0, parent.width - 24)
                                height: topCard.height
                                opacity: 0.42
                                visible: groupDelegate.count >= 3
                            }

                            Ui.Card {
                                x: 6
                                y: 5
                                width: Math.max(0, parent.width - 12)
                                height: topCard.height
                                opacity: 0.70
                                visible: groupDelegate.count >= 2
                            }

                            Ui.Card {
                                id: topCard
                                width: parent.width
                                implicitHeight: topContent.implicitHeight

                                NotificationCard {
                                    id: topContent
                                    width: parent.width
                                    badgeCutout: Theme.raised
                                    cornerRadius: Metrics.rCard
                                    record: Sys.Notifications.recordFor(stackWrap.topId, Sys.Notifications.revision)
                                    age: Sys.Notifications.ageFor(stackWrap.topId, Sys.Notifications.revision)
                                    stackBadge: groupDelegate.multi ? groupDelegate.count : 0
                                    expanded: root.isEntryExpanded(stackWrap.topId)

                                    onActivated: {
                                        if (groupDelegate.multi && groupDelegate.group) {
                                            root.setGroupExpanded(groupDelegate.group.appKey, true);
                                        } else if (Sys.Notifications.invokeDefault(stackWrap.topId)) {
                                            root.state.close();
                                        }
                                    }
                                    onDismissed: {
                                        if (groupDelegate.multi && groupDelegate.group)
                                            Sys.Notifications.dismissGroup(groupDelegate.group.appKey);
                                        else
                                            Sys.Notifications.dismissEntry(stackWrap.topId);
                                    }
                                    onActionInvoked: identifier => {
                                        Sys.Notifications.invokeAction(stackWrap.topId, identifier);
                                        root.state.close();
                                    }
                                    onExpandToggled: root.setEntryExpanded(stackWrap.topId, !root.isEntryExpanded(stackWrap.topId))
                                }
                            }
                        }

                        // Expanded group header and individual cards.
                        RowLayout {
                            Layout.fillWidth: true
                            Layout.preferredHeight: 24
                            Layout.leftMargin: Metrics.s1
                            Layout.rightMargin: Metrics.s1
                            spacing: Metrics.s2
                            visible: groupDelegate.isExpanded

                            Ui.AppIcon {
                                size: 16
                                iconName: groupDelegate.group?.appIcon ?? ""
                                label: groupDelegate.group?.appName ?? ""
                            }

                            Ui.Label {
                                text: groupDelegate.group?.appName ?? ""
                                role: "caption"
                                font.weight: Theme.weightMedium
                                color: Theme.textSecondary
                                elide: Text.ElideRight
                                Layout.maximumWidth: 180
                            }

                            Ui.Label {
                                text: groupDelegate.count
                                role: "caption"
                                numeric: true
                                color: Theme.textQuaternary
                            }

                            Item {
                                Layout.fillWidth: true
                            }

                            Ui.Pressable {
                                radius: Metrics.rPill
                                implicitWidth: lessLabel.implicitWidth + Metrics.s2 * 2
                                implicitHeight: 20
                                onClicked: {
                                    if (groupDelegate.group)
                                        root.setGroupExpanded(groupDelegate.group.appKey, false);
                                }

                                Ui.Label {
                                    id: lessLabel
                                    anchors.centerIn: parent
                                    text: "Show less"
                                    role: "caption"
                                    font.weight: Theme.weightMedium
                                    color: Theme.textSecondary
                                }
                            }

                            Ui.IconButton {
                                name: "close"
                                size: 20
                                iconSize: 13
                                radius: 5
                                iconColor: Theme.textTertiary
                                onClicked: {
                                    if (groupDelegate.group)
                                        Sys.Notifications.dismissGroup(groupDelegate.group.appKey);
                                }
                            }
                        }

                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: Metrics.s1 + 2
                            visible: groupDelegate.isExpanded

                            Repeater {
                                model: groupDelegate.isExpanded ? groupDelegate.count : 0

                                Ui.Card {
                                    id: itemCard

                                    required property int index
                                    readonly property int entryId: groupDelegate.entryIds[itemCard.index] ?? -1

                                    Layout.fillWidth: true
                                    implicitHeight: itemContent.implicitHeight

                                    NotificationCard {
                                        id: itemContent
                                        width: parent.width
                                        badgeCutout: Theme.raised
                                        cornerRadius: Metrics.rCard
                                        record: Sys.Notifications.recordFor(itemCard.entryId, Sys.Notifications.revision)
                                        age: Sys.Notifications.ageFor(itemCard.entryId, Sys.Notifications.revision)
                                        expanded: root.isEntryExpanded(itemCard.entryId)

                                        onActivated: {
                                            if (Sys.Notifications.invokeDefault(itemCard.entryId))
                                                root.state.close();
                                        }
                                        onDismissed: Sys.Notifications.dismissEntry(itemCard.entryId)
                                        onActionInvoked: identifier => {
                                            Sys.Notifications.invokeAction(itemCard.entryId, identifier);
                                            root.state.close();
                                        }
                                        onExpandToggled: root.setEntryExpanded(itemCard.entryId, !root.isEntryExpanded(itemCard.entryId))
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // A sibling of the list: inside the Flickable it centers on a zero-high rect.
        Item {
            Layout.fillWidth: true
            Layout.fillHeight: true
            visible: Sys.Notifications.historyCount === 0

            Column {
                anchors.centerIn: parent
                spacing: Metrics.s2

                Rectangle {
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: 44
                    height: 44
                    radius: 22
                    color: Sys.Notifications.dnd ? Theme.accentSoft : Theme.fillTrack
                    antialiasing: true

                    Ui.Icon {
                        anchors.centerIn: parent
                        name: Sys.Notifications.dnd ? "bell-off" : "bell"
                        size: Metrics.iconLg
                        color: Sys.Notifications.dnd ? Theme.accent : Theme.textTertiary
                    }
                }

                Ui.Label {
                    anchors.horizontalCenter: parent.horizontalCenter
                    text: Sys.Notifications.dnd ? "Do Not Disturb" : "All caught up"
                    role: "body"
                    font.weight: Theme.weightMedium
                    color: Theme.textSecondary
                }

                Ui.Label {
                    anchors.horizontalCenter: parent.horizontalCenter
                    text: Sys.Notifications.dnd ? "Notifications are silenced" : "No notifications"
                    role: "caption"
                    color: Theme.textQuaternary
                }
            }
        }
    }
}
