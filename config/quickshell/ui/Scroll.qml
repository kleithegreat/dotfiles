import QtQuick
import qs

// Wheel input glides to a target, stretching past an edge by hand; see docs/quickshell.md.
Flickable {
    id: root

    property bool indicator: true

    clip: true
    contentWidth: width
    // The wheel bypasses Flickable's bounds; see docs/quickshell.md.
    boundsBehavior: Flickable.DragAndOvershootBounds
    pixelAligned: true

    readonly property real _limit: Math.max(0, contentHeight - height)
    property real _target: 0
    // Hover cannot drive the indicator: rows take hover, so the Flickable never sees it.
    property bool _recent: false

    function scrollTo(position, curve) {
        recoil.stop();
        _target = position;
        glide.to = position;
        glide.easing.bezierCurve = curve || Motion.enter;
        glide.restart();
    }

    function _scrollBy(delta) {
        const next = (glide.running ? _target : contentY) + delta;
        const past = next < 0 ? -next : next > _limit ? next - _limit : 0;
        if (past === 0) {
            scrollTo(next);
            return;
        }
        recoil.stop();
        _target = next;
        glide.to = next < 0 ? -Metrics.resist(past) : _limit + Metrics.resist(past);
        glide.easing.bezierCurve = Motion.enter;
        glide.restart();
        recoil.restart();
    }

    // Springs back once the input stops; holding against the end stays stretched.
    Timer {
        id: recoil
        interval: Motion.instant
        onTriggered: root.scrollTo(Math.max(0, Math.min(root._limit, root._target)), Motion.standard)
    }

    NumberAnimation {
        id: glide
        target: root
        property: "contentY"
        duration: Motion.quick
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Motion.enter
    }

    WheelHandler {
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
        enabled: root._limit > 0
        onWheel: event => root._scrollBy(-event.angleDelta.y / 120 * Metrics.wheelStep)
    }

    onContentYChanged: {
        _recent = true;
        settle.restart();
    }

    Timer {
        id: settle
        interval: 900
        onTriggered: root._recent = false
    }

    Rectangle {
        // Caller content is appended after this and would paint over it.
        z: 10
        anchors.right: parent.right
        anchors.rightMargin: 2
        width: 3
        radius: width / 2
        color: Theme.textQuaternary
        visible: root.indicator && root._limit > 0
        opacity: root.moving || root._recent ? 0.85 : 0
        y: root.contentY + Math.max(0, Math.min(1, root.contentY / Math.max(1, root._limit))) * (root.height - height)
        height: Math.max(28, root.height * (root.height / Math.max(1, root.contentHeight)))

        Behavior on opacity {
            Anim {
                duration: Motion.settled
            }
        }
    }
}
