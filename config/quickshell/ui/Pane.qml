import QtQuick
import QtQuick.Layouts
import qs

// Scrollable settings-pane skeleton; child sections stack into its column.
Scroll {
    id: root

    default property alias content: body.data

    contentHeight: body.height

    ColumnLayout {
        id: body
        width: root.width
        spacing: Metrics.s4
    }
}
