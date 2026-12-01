pragma Singleton

import QtQuick

// Material 3's expressive motion tokens. Pick by intent, not by feel.
QtObject {
    // A state flip the pointer is already committed to — hover, press, toggle.
    readonly property int instant: 150
    // The default: anything the eye should follow, and every exit.
    readonly property int quick: 250
    // Surfaces arriving, content re-laying out.
    readonly property int settled: 450
    // How far a part trails the surface it sits on.
    readonly property int follow: 70

    // Easing.BezierSpline control points: [cx1, cy1, cx2, cy2, 1, 1]

    // Colour and opacity.
    readonly property var standard: [0.2, 0.0, 0.0, 1.0, 1.0, 1.0]
    // Travel that must land exactly: scrolling, a panel resizing to its content.
    readonly property var enter: [0.05, 0.7, 0.1, 1.0, 1.0, 1.0]
    // Gets out of the way. Exits are never as slow as entrances.
    readonly property var exit: [0.3, 0.0, 0.8, 0.15, 1.0, 1.0]
    // Position and scale only: on opacity the overshoot clamps and reads as a pop.
    readonly property var spring: [0.38, 1.21, 0.22, 1.0, 1.0, 1.0]

    readonly property real emergeScale: 0.92

    // SpringAnimation units for geometry that can be retargeted: ~180 ms to 86 %, ~1 % overshoot.
    readonly property real stiffness: 3.5
    readonly property real damping: 0.35
}
