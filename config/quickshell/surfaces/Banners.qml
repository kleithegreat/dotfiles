import QtQuick
import Quickshell
import Quickshell.Wayland
import qs
import qs.ui as Ui
import qs.services as Sys

PanelWindow {
    id: window

    readonly property int cardWidth: 368
    readonly property int cardElevation: 30
    readonly property int pad: Metrics.shadowReach(cardElevation)

    anchors.top: true
    anchors.right: true
    margins.top: Metrics.detachment - pad
    // Flush to the screen edge; no shadow can be shown past it anyway.
    margins.right: 0
    implicitWidth: cardWidth + Metrics.gap + pad
    implicitHeight: Math.max(1, stack.visualHeight + pad * 2)
    color: "transparent"
    visible: Sys.Notifications.bannerModel.count > 0
    exclusionMode: ExclusionMode.Ignore
    // Only active cards take clicks; the shadow's margin is desktop.
    mask: Region {
        x: stack.x
        y: stack.y
        width: stack.width
        height: Math.max(1, stack.activeHeight)
    }
    WlrLayershell.namespace: "quickshell:banners"
    WlrLayershell.layer: WlrLayer.Overlay

    Item {
        id: stack
        anchors.top: parent.top
        anchors.topMargin: window.pad
        anchors.right: parent.right
        anchors.rightMargin: Metrics.gap
        width: window.cardWidth

        property var heights: ({})
        property int layoutRev: 0

        function setHeight(entryId, h) {
            if (heights[entryId] === h)
                return;
            const next = Object.assign({}, heights);
            next[entryId] = h;
            heights = next;
            layoutRev++;
        }

        function dropHeight(entryId) {
            if (heights[entryId] === undefined)
                return;
            const next = Object.assign({}, heights);
            delete next[entryId];
            heights = next;
            layoutRev++;
        }

        function targetYFor(idx, _rev) {
            const model = Sys.Notifications.bannerModel;
            let total = 0;
            for (let i = 0; i < idx && i < model.count; i++) {
                const row = model.get(i);
                if (row.closing)
                    continue;
                total += (heights[row.entryId] ?? 68) + Metrics.s2;
            }
            return total;
        }

        readonly property int activeHeight: {
            void layoutRev;
            const model = Sys.Notifications.bannerModel;
            let total = 0;
            let count = 0;
            for (let i = 0; i < model.count; i++) {
                const row = model.get(i);
                if (row.closing)
                    continue;
                if (count > 0)
                    total += Metrics.s2;
                total += heights[row.entryId] ?? 68;
                count++;
            }
            return total;
        }

        readonly property int visualHeight: {
            void layoutRev;
            const model = Sys.Notifications.bannerModel;
            let maxBottom = activeHeight;
            let running = 0;
            for (let i = 0; i < model.count; i++) {
                const row = model.get(i);
                const h = heights[row.entryId] ?? 68;
                if (running + h > maxBottom)
                    maxBottom = running + h;
                if (!row.closing)
                    running += h + Metrics.s2;
            }
            return maxBottom;
        }

        Connections {
            target: Sys.Notifications.bannerModel
            function onCountChanged() {
                stack.layoutRev++;
            }
            function onDataChanged() {
                stack.layoutRev++;
            }
            function onRowsMoved() {
                stack.layoutRev++;
            }
        }

        Repeater {
            model: Sys.Notifications.bannerModel

            Ui.Surface {
                id: card

                required property int index
                required property int entryId
                required property bool closing
                required property int dwell
                required property int remaining
                required property bool paused

                property bool expanded: false
                property bool _placed: false
                property real _frozenY: 0
                property real slide: 40

                width: stack.width
                height: cardBody.implicitHeight
                radius: Metrics.rPanel
                elevation: window.cardElevation
                tint: Theme.base

                opacity: 0
                scale: 0.96
                transformOrigin: Item.Right
                y: ySpring.value

                transform: Translate {
                    x: card.slide
                }

                Ui.Spring {
                    id: ySpring
                    to: card.closing ? card._frozenY : stack.targetYFor(card.index, stack.layoutRev)
                    animate: card._placed
                }

                onHeightChanged: stack.setHeight(card.entryId, card.height)
                onClosingChanged: {
                    if (card.closing) {
                        card._frozenY = ySpring.value;
                        arriveAnim.stop();
                        exitAnim.restart();
                    }
                }

                Component.onCompleted: {
                    stack.setHeight(card.entryId, card.height);
                    Qt.callLater(() => {
                        card._placed = true;
                    });
                    if (!card.closing)
                        arriveAnim.restart();
                }

                Component.onDestruction: {
                    if (!card.closing)
                        Sys.Notifications.setBannerPaused(card.entryId, false);
                    stack.dropHeight(card.entryId);
                }

                ParallelAnimation {
                    id: arriveAnim

                    Ui.Anim {
                        target: card
                        property: "opacity"
                        to: 1
                        duration: Motion.quick
                        easing.bezierCurve: Motion.standard
                    }
                    Ui.Anim {
                        target: card
                        property: "slide"
                        to: 0
                        duration: Motion.settled
                        easing.bezierCurve: Motion.spring
                    }
                    Ui.Anim {
                        target: card
                        property: "scale"
                        to: 1
                        duration: Motion.settled
                        easing.bezierCurve: Motion.spring
                    }
                }

                ParallelAnimation {
                    id: exitAnim

                    Ui.Anim {
                        target: card
                        property: "opacity"
                        to: 0
                        duration: Motion.quick
                        easing.bezierCurve: Motion.exit
                    }
                    Ui.Anim {
                        target: card
                        property: "slide"
                        to: 32
                        duration: Motion.quick
                        easing.bezierCurve: Motion.exit
                    }
                    Ui.Anim {
                        target: card
                        property: "scale"
                        to: 0.96
                        duration: Motion.quick
                        easing.bezierCurve: Motion.exit
                    }
                }

                NotificationCard {
                    id: cardBody
                    width: parent.width
                    bannerMode: true
                    badgeCutout: Theme.base
                    cornerRadius: Metrics.rPanel
                    record: Sys.Notifications.recordFor(card.entryId, Sys.Notifications.revision)
                    age: Sys.Notifications.ageFor(card.entryId, Sys.Notifications.revision)
                    expanded: card.expanded
                    dwell: card.dwell
                    remaining: card.remaining
                    paused: card.paused
                    closing: card.closing

                    onCardHoveredChanged: {
                        if (!card.closing)
                            Sys.Notifications.setBannerPaused(card.entryId, cardBody.cardHovered);
                    }
                    onActivated: {
                        if (!Sys.Notifications.invokeDefault(card.entryId) && !cardBody.truncated)
                            Sys.Notifications.dismissEntry(card.entryId);
                    }
                    onExpandToggled: card.expanded = !card.expanded
                    onDismissed: Sys.Notifications.dismissEntry(card.entryId)
                    onActionInvoked: identifier => Sys.Notifications.invokeAction(card.entryId, identifier)
                }
            }
        }
    }
}
