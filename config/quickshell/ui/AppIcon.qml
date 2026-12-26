import QtQuick
import Quickshell
import qs

// App icon squircle resolving desktop icon names with a clean monogram fallback.
Item {
    id: root

    property string iconName: ""
    property string label: ""
    property int size: 28

    // Check existence first so missing theme icons do not load Qt's magenta checkerboard ([[quickshell]]).
    readonly property string resolvedPath: {
        if (iconName === "")
            return "";
        const themed = iconName.match(/^image:\/\/icon\/([^?]+)/);
        if (themed)
            return Quickshell.iconPath(decodeURIComponent(themed[1]), true) !== "" ? iconName : "";
        if (iconName.charAt(0) === "/")
            return "file://" + iconName;
        if (iconName.indexOf("://") >= 0)
            return iconName;
        return Quickshell.iconPath(iconName, true);
    }

    implicitWidth: size
    implicitHeight: size

    Image {
        id: icon
        anchors.fill: parent
        source: root.resolvedPath
        sourceSize.width: Math.max(1, Math.round(root.size * Screen.devicePixelRatio))
        sourceSize.height: Math.max(1, Math.round(root.size * Screen.devicePixelRatio))
        fillMode: Image.PreserveAspectFit
        asynchronous: true
        cache: true
        smooth: true
        visible: root.resolvedPath !== "" && status === Image.Ready
    }

    Rectangle {
        anchors.fill: parent
        radius: Math.round(root.size * 0.28)
        color: Theme.accentSoft
        visible: !icon.visible
        antialiasing: true

        Label {
            anchors.centerIn: parent
            text: root.label !== "" ? root.label.slice(0, 1).toUpperCase() : "?"
            font.pixelSize: Math.max(9, Math.round(root.size * 0.54))
            font.weight: Theme.weightSemi
            color: Theme.accent
        }
    }
}
