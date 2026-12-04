import QtQuick
import qs
import qs.ui as Ui
import qs.services as Sys

// Every clickable bar item is this, so the bar reads as one object.
Ui.Pressable {
    id: root

    property ShellState shell: null
    property string hint: ""
    // The surface this item opens, published so a keybind can find it.
    property string surface: ""

    signal moved(string surface, real at)

    onXChanged: root.publish()
    onWidthChanged: root.publish()
    Component.onCompleted: root.publish()

    function publish() {
        if (surface === "")
            return;
        if (shell)
            shell.setOrigin(surface, root.anchorPoint());
        else
            root.moved(surface, root.anchorPoint());
    }

    // Screen x of this item's center. Asked for, never bound: mapping functions do not re-evaluate.
    function anchorPoint() {
        return mapToItem(null, width / 2, 0).x;
    }

    signal activated(real anchor)

    onHoveredChanged: {
        if (hovered)
            Sys.Hint.request(root.hint, root.anchorPoint());
        else
            Sys.Hint.clear();
    }

    implicitHeight: Metrics.barItemHeight
    implicitWidth: Math.max(Metrics.barItemHeight, contentWidth + Metrics.s2 * 2)
    radius: Metrics.rControl
    pressScale: 0.94

    required property real contentWidth

    onClicked: {
        Sys.Hint.clear();
        if (root.shell && root.surface !== "")
            root.shell.open(root.surface, root.anchorPoint());
        else
            root.activated(root.anchorPoint());
    }
}
