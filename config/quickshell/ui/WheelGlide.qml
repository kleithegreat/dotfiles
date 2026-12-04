import QtQuick
import qs

// Wheel input glides `flick` along the vertical axis, stretching past an edge by hand; see docs/quickshell.md.
Item {
    id: root

    required property Flickable flick
    property bool active: true

    readonly property bool running: glide.running
    readonly property real limit: Math.max(0, flick.contentHeight - flick.height)
    property real _target: 0

    anchors.fill: parent

    function scrollTo(position, curve) {
        recoil.stop();
        _target = position;
        glide.to = position;
        glide.easing.bezierCurve = curve || Motion.enter;
        glide.restart();
    }

    function scrollBy(delta) {
        const current = flick.contentY;
        const next = (glide.running ? _target : current) + delta;
        const past = next < 0 ? -next : next > limit ? next - limit : 0;

        if (past === 0) {
            scrollTo(next);
            return;
        }

        recoil.stop();
        _target = next;
        glide.to = next < 0 ? -Metrics.resist(past) : limit + Metrics.resist(past);
        glide.easing.bezierCurve = Motion.enter;
        glide.restart();
        recoil.restart();
    }

    // Springs back once the input stops; holding against the end stays stretched.
    Timer {
        id: recoil
        interval: Motion.instant
        onTriggered: root.scrollTo(Math.max(0, Math.min(root.limit, root._target)), Motion.standard)
    }

    NumberAnimation {
        id: glide
        target: root.flick
        property: "contentY"
        duration: Motion.quick
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Motion.enter
    }

    WheelHandler {
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
        enabled: root.active && root.limit > 0
        onWheel: event => root.scrollBy(-event.angleDelta.y / 120 * Metrics.wheelStep)
    }
}
