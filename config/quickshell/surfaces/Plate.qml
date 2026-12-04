import QtQuick
import QtQuick.Shapes
import QtQuick.Effects
import qs
import qs.ui as Ui
import qs.services as Sys

// The bar and its open drawer are one outline, so a drawer grows out of the bar rather than over it.
Item {
    id: root

    required property ShellState state

    property alias bar: band.data
    default property alias drawers: stage.data
    // The only part of the plate that takes the pointer while nothing is open.
    readonly property Item reach: band

    anchors.fill: parent

    readonly property Item page: {
        const pages = stage.children;
        for (let i = 0; i < pages.length; i++) {
            if (pages[i].shown)
                return pages[i];
        }
        return null;
    }

    // ── Geometry ───────────────────────────────────────────────────────────
    readonly property real barLeft: Metrics.barMargin
    readonly property real barTop: Metrics.barMargin
    readonly property real barRight: width - Metrics.barMargin
    readonly property real barBottom: barTop + Metrics.barHeight
    readonly property real rounding: Math.min(Metrics.barHeight / 2, Sys.Appearance.value("hypr_rounding", Metrics.rBar))
    readonly property real fillet: Metrics.rPanel

    // Animated toward the page; collapses into the summoning control when nothing is shown.
    Ui.Spring {
        id: wSpring
        to: root.page ? root.page.panelWidth : 0
    }
    Ui.Spring {
        id: hSpring
        to: root.page ? root.page.panelHeight : 0
    }
    // A closed drawer re-centres at once; an open one travels to its next control.
    Ui.Spring {
        id: cxSpring
        to: root.state.anchor
        animate: root.h > 0.5
    }

    readonly property real w: wSpring.value
    readonly property real h: hSpring.value
    readonly property real cx: cxSpring.value
    readonly property real dw: Math.max(0, w)
    readonly property real dh: Math.max(0, h)
    readonly property bool open: dh > 0.5
    // Kept clear of the bar's own corners so each fillet has room.
    readonly property real dl: Math.max(barLeft + rounding + fillet, Math.min(barRight - rounding - fillet - dw, cx - dw / 2))
    readonly property real dr: dl + dw
    readonly property real corner: Math.min(Metrics.rPanel, dw / 2, dh / 2)
    readonly property real flare: Math.max(0, Math.min(fillet, dh - corner))

    // ── Shape ──────────────────────────────────────────────────────────────
    RectangularShadow {
        x: root.barLeft
        y: root.barTop
        width: root.barRight - root.barLeft
        height: Metrics.barHeight
        radius: root.rounding
        blur: 9
        offset: Qt.vector2d(0, Metrics.shadowDrop(9))
        color: Theme.shadow
        cached: true
    }

    RectangularShadow {
        x: root.dl
        y: root.barBottom
        width: root.dw
        height: root.dh
        radius: root.corner
        blur: 34
        offset: Qt.vector2d(0, Metrics.shadowDrop(34))
        color: Theme.shadow
        visible: root.dh > 0.5
    }

    Shape {
        x: 0
        y: 0
        width: root.width
        height: Math.ceil(root.barBottom + root.dh) + 2
        preferredRendererType: Shape.CurveRenderer

        ShapePath {
            fillColor: Theme.glassBar
            strokeColor: Qt.tint(Theme.glassBar, Theme.rim)
            strokeWidth: Metrics.hairline

            Behavior on fillColor {
                Ui.Tint {
                    duration: Motion.quick
                }
            }

            startX: root.barLeft + root.rounding
            startY: root.barTop

            PathLine {
                x: root.barRight - root.rounding
                y: root.barTop
            }
            PathArc {
                x: root.barRight
                y: root.barTop + root.rounding
                radiusX: root.rounding
                radiusY: root.rounding
            }
            PathLine {
                x: root.barRight
                y: root.barBottom - root.rounding
            }
            PathArc {
                x: root.barRight - root.rounding
                y: root.barBottom
                radiusX: root.rounding
                radiusY: root.rounding
            }
            PathLine {
                x: root.dr + root.flare
                y: root.barBottom
            }
            PathArc {
                x: root.dr
                y: root.barBottom + root.flare
                radiusX: root.flare
                radiusY: root.flare
                direction: PathArc.Counterclockwise
            }
            PathLine {
                x: root.dr
                y: root.barBottom + root.dh - root.corner
            }
            PathArc {
                x: root.dr - root.corner
                y: root.barBottom + root.dh
                radiusX: root.corner
                radiusY: root.corner
            }
            PathLine {
                x: root.dl + root.corner
                y: root.barBottom + root.dh
            }
            PathArc {
                x: root.dl
                y: root.barBottom + root.dh - root.corner
                radiusX: root.corner
                radiusY: root.corner
            }
            PathLine {
                x: root.dl
                y: root.barBottom + root.flare
            }
            PathArc {
                x: root.dl - root.flare
                y: root.barBottom
                radiusX: root.flare
                radiusY: root.flare
                direction: PathArc.Counterclockwise
            }
            PathLine {
                x: root.barLeft + root.rounding
                y: root.barBottom
            }
            PathArc {
                x: root.barLeft
                y: root.barBottom - root.rounding
                radiusX: root.rounding
                radiusY: root.rounding
            }
            PathLine {
                x: root.barLeft
                y: root.barTop + root.rounding
            }
            PathArc {
                x: root.barLeft + root.rounding
                y: root.barTop
                radiusX: root.rounding
                radiusY: root.rounding
            }
        }
    }

    // ── Contents ───────────────────────────────────────────────────────────
    // Both hold presses on the plate's own background, which are not outside presses.
    MouseArea {
        id: band
        x: root.barLeft
        y: root.barTop
        width: root.barRight - root.barLeft
        height: Metrics.barHeight
        acceptedButtons: Qt.AllButtons
    }

    MouseArea {
        id: stage
        x: root.dl
        y: root.barBottom
        width: root.dw
        height: root.dh
        acceptedButtons: Qt.AllButtons
        clip: true
    }
}
