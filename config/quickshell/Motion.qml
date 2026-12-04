pragma Singleton

import QtQuick

// Motion tokens, timed to Hyprland's own animations. Pick by intent, not by feel.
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

    // Color and opacity: Hyprland's `myBezier` (config/hypr/appearance.lua), so fades keep the compositor's rhythm.
    readonly property var standard: [0.05, 0.9, 0.1, 1.05, 1.0, 1.0]
    // Travel that must land exactly: scrolling, a panel resizing to its content.
    readonly property var enter: [0.05, 0.7, 0.1, 1.0, 1.0, 1.0]
    // Gets out of the way. Exits are never as slow as entrances.
    readonly property var exit: [0.3, 0.0, 0.8, 0.15, 1.0, 1.0]
    // Position and scale only: on opacity the overshoot clamps and reads as a pop.
    readonly property var spring: [0.38, 1.21, 0.22, 1.0, 1.0, 1.0]

    readonly property real emergeScale: 0.96

    // Continuous-time damped spring parameters (rad/s, damping ratio) for retargetable geometry:
    // ~80 ms to 82 %, ~0.5 % overshoot, settled by ~300 ms — tracks `myBezier` a beat behind Hyprland's 4.
    readonly property real springFrequency: 34
    readonly property real springDamping: 0.86
    // Tighter spring for small controls (toggles, segmented pills, sidebar indicator).
    readonly property real springSnappyFrequency: 44
    readonly property real springSnappyDamping: 0.88
}
