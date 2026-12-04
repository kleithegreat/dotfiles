import QtQuick
import qs

// Continuous-time damped spring driven by FrameAnimation.
// Qt's SpringAnimation steps in 16 ms ticks, stuttering on high-refresh displays ([[quickshell]]).
FrameAnimation {
    id: root

    required property real to
    property bool animate: true
    property real omega: Motion.springFrequency
    property real zeta: Motion.springDamping
    property real epsilon: 0.1

    property real value: 0
    property real _velocity: 0
    property bool _ready: false

    running: false

    Component.onCompleted: {
        root.value = root.to;
        root._ready = true;
    }

    onToChanged: {
        if (!root._ready || !root.animate) {
            root.running = false;
            root.value = root.to;
            root._velocity = 0;
            return;
        }
        if (Math.abs(root.to - root.value) <= root.epsilon && Math.abs(root._velocity) <= root.epsilon * root.omega) {
            root.running = false;
            root.value = root.to;
            root._velocity = 0;
        } else {
            root.running = true;
        }
    }

    onTriggered: {
        // Clamp dt so a paused window or slow first frame cannot overshoot.
        const dt = Math.min(root.frameTime, 0.05);
        if (dt <= 0)
            return;

        const x0 = root.value - root.to;
        const v0 = root._velocity;
        const w = root.omega;
        const z = root.zeta;

        let x1;
        let v1;
        if (z < 1) {
            const wd = w * Math.sqrt(1 - z * z);
            const decay = Math.exp(-z * w * dt);
            const c = Math.cos(wd * dt);
            const s = Math.sin(wd * dt);
            const b = (v0 + z * w * x0) / wd;
            x1 = decay * (x0 * c + b * s);
            v1 = decay * (v0 * c - ((z * w * v0 + w * w * x0) / wd) * s);
        } else {
            const decay = Math.exp(-w * dt);
            const b = v0 + w * x0;
            x1 = decay * (x0 + b * dt);
            v1 = decay * (v0 - w * b * dt);
        }

        if (Math.abs(x1) <= root.epsilon && Math.abs(v1) <= root.epsilon * w) {
            root.value = root.to;
            root._velocity = 0;
            root.running = false;
        } else {
            root.value = root.to + x1;
            root._velocity = v1;
        }
    }
}
