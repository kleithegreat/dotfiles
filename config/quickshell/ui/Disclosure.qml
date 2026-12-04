import QtQuick
import QtQuick.Layouts
import qs

// Smooth spring-driven collapsible container for inline disclosures.
Item {
    id: root

    property bool open: false
    default property alias content: inner.data

    Layout.fillWidth: true
    implicitHeight: Math.max(0, hSpring.value)
    visible: open || hSpring.value > 0.5
    clip: hSpring.running || !open

    Spring {
        id: hSpring
        to: root.open ? inner.implicitHeight : 0
        omega: Motion.springSnappyFrequency
        zeta: 0.94
    }

    ColumnLayout {
        id: inner
        width: parent.width
        spacing: 0
        opacity: root.open ? 1 : 0

        Behavior on opacity {
            Anim {
                duration: Motion.instant
            }
        }
    }
}
