import QtQuick
import qs
import qs.ui as Ui

// A bar item whose whole content is one icon, optionally carrying an unread dot.
BarItem {
    id: root

    property string icon: ""
    property color tint: hovered ? Theme.text : Theme.textSecondary
    property bool badge: false
    property color badgeColor: Theme.accent

    contentWidth: Metrics.barIcon

    Ui.Icon {
        id: glyph
        anchors.centerIn: parent
        name: root.icon
        size: Metrics.barIcon
        color: root.tint
    }

    Rectangle {
        width: 6
        height: 6
        radius: 3
        color: root.badgeColor
        visible: root.badge
        anchors.horizontalCenter: glyph.right
        anchors.verticalCenter: glyph.top
        antialiasing: true

        border.width: 1.5
        border.color: Theme.glassBar
    }
}
