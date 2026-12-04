import QtQuick
import QtQuick.Effects
import qs

Item {
    id: root

    property url source: ""
    property string fallback: "photo"
    property real radius: Metrics.rCard
    property int maxSourceWidth: 0
    property bool cache: true
    readonly property bool loaded: picture.status === Image.Ready

    Rectangle {
        anchors.fill: parent
        radius: root.radius
        color: Theme.fillTrack
        visible: !root.loaded
        antialiasing: true

        Icon {
            anchors.centerIn: parent
            name: root.fallback
            size: Math.round(Math.min(parent.width, parent.height) * 0.45)
            color: Theme.textSecondary
        }
    }

    Image {
        id: picture
        anchors.fill: parent
        source: root.source
        asynchronous: true
        cache: root.cache
        smooth: true
        fillMode: Image.PreserveAspectCrop
        sourceSize.width: {
            const target = Math.max(1, Math.round(width * Screen.devicePixelRatio));
            return root.maxSourceWidth > 0 ? Math.min(root.maxSourceWidth, target) : target;
        }
        sourceSize.height: Math.max(1, Math.round(height * Screen.devicePixelRatio))
        visible: false
    }

    Item {
        id: corners
        width: root.width
        height: root.height
        visible: false
        layer.enabled: true
        layer.smooth: true

        Rectangle {
            width: root.width
            height: root.height
            radius: root.radius
            antialiasing: true
        }
    }

    MultiEffect {
        anchors.fill: picture
        source: picture
        maskEnabled: true
        maskSource: corners
        visible: root.loaded
    }
}
