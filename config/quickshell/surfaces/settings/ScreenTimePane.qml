import QtQuick
import QtQuick.Layouts
import qs
import qs.ui as Ui
import qs.services as Sys

Ui.Scroll {
    id: root

    contentHeight: body.height

    // "day" | "week"
    property string scope: "day"
    property int selectedDay: -1
    property bool showAllApps: false
    property int hoveredBar: -1
    property var hoveredMonthDay: null

    readonly property int todayIndex: {
        for (let i = 0; i < Sys.FocusTime.week.length; i++) {
            if (Sys.FocusTime.week[i]?.is_target)
                return i;
        }
        return -1;
    }

    readonly property int activeDayIndex: {
        if (selectedDay >= 0 && selectedDay < Sys.FocusTime.week.length)
            return selectedDay;
        if (todayIndex >= 0)
            return todayIndex;
        return Math.max(0, Sys.FocusTime.week.length - 1);
    }

    readonly property var activeDay: Sys.FocusTime.week[activeDayIndex] ?? null

    readonly property int heroTotal: scope === "week" ? Sys.FocusTime.weekTotal : (activeDay?.total ?? Sys.FocusTime.today)

    readonly property var activeApps: {
        if (scope === "week")
            return Sys.FocusTime.weekApps;
        if (activeDay && activeDay.apps !== undefined && activeDay.apps.length > 0)
            return activeDay.apps;
        if (activeDayIndex === todayIndex)
            return Sys.FocusTime.apps;
        return [];
    }

    readonly property int peakSeconds: {
        let most = 3600;
        for (let i = 0; i < Sys.FocusTime.week.length; i++)
            most = Math.max(most, Sys.FocusTime.week[i]?.total ?? 0);
        const hours = Math.max(2, Math.ceil(most / 7200) * 2);
        return hours * 3600;
    }

    readonly property int peakHours: Math.round(peakSeconds / 3600)

    readonly property int monthPeak: {
        let most = 1;
        for (let i = 0; i < Sys.FocusTime.month.length; i++) {
            const entry = Sys.FocusTime.month[i];
            if (entry)
                most = Math.max(most, entry.total || 0);
        }
        return most;
    }

    readonly property var deltaInfo: {
        if (scope === "week") {
            const prev = Sys.FocusTime.prevWeekAverage;
            const cur = Sys.FocusTime.average;
            if (prev <= 0 || cur <= 0)
                return null;
            const pct = Math.round(((cur - prev) / prev) * 100);
            return {
                text: (pct >= 0 ? "+" : "") + pct + "% vs last week",
                color: pct >= 0 ? Theme.accent : Theme.positive
            };
        }
        const avg = Sys.FocusTime.average;
        if (avg <= 0 || heroTotal <= 0)
            return null;
        const pct = Math.round(((heroTotal - avg) / avg) * 100);
        return {
            text: (pct >= 0 ? "+" : "") + pct + "% vs avg",
            color: pct >= 0 ? Theme.accent : Theme.positive
        };
    }

    function monthCellColor(entry) {
        if (!entry || (entry.total || 0) <= 0)
            return Theme.fillTrack;
        const ratio = entry.total / root.monthPeak;
        if (ratio >= 0.75)
            return Theme.withAlpha(Theme.accent, 0.95);
        if (ratio >= 0.5)
            return Theme.withAlpha(Theme.accent, 0.70);
        if (ratio >= 0.25)
            return Theme.withAlpha(Theme.accent, 0.45);
        return Theme.withAlpha(Theme.accent, 0.22);
    }

    function formatShortDate(iso) {
        if (!iso)
            return "";
        const d = new Date(iso + "T12:00:00");
        return Qt.formatDate(d, "MMM d");
    }

    ColumnLayout {
        id: body
        width: root.width
        spacing: Metrics.s4

        // ── Summary & Weekly Chart ─────────────────────────────────────────
        Ui.Card {
            Layout.fillWidth: true
            implicitHeight: summaryCol.implicitHeight + Metrics.s4 * 2

            ColumnLayout {
                id: summaryCol
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.top: parent.top
                anchors.margins: Metrics.s4
                spacing: Metrics.s3

                RowLayout {
                    Layout.fillWidth: true
                    spacing: Metrics.s3

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 2

                        RowLayout {
                            spacing: Metrics.s2

                            Ui.Label {
                                text: root.scope === "week" ? Sys.FocusTime.weekRange : (root.activeDayIndex === root.todayIndex ? "Today · " + Sys.FocusTime.weekRange : (root.activeDay?.day ?? "") + " · " + root.formatShortDate(root.activeDay?.date ?? ""))
                                role: "section"
                            }

                            Ui.Label {
                                text: {
                                    if (root.hoveredBar >= 0 && root.hoveredBar < Sys.FocusTime.week.length) {
                                        const entry = Sys.FocusTime.week[root.hoveredBar];
                                        return (entry?.day ?? "") + " · " + Sys.FocusTime.format(entry?.total ?? 0);
                                    }
                                    return "";
                                }
                                role: "caption"
                                color: Theme.accent
                                visible: text !== ""
                            }
                        }

                        RowLayout {
                            spacing: Metrics.s2

                            Ui.Label {
                                text: Sys.FocusTime.format(root.heroTotal)
                                role: "title"
                                font.pixelSize: Theme.sizeTitle + 4
                                numeric: true
                            }

                            Rectangle {
                                Layout.preferredWidth: deltaLbl.implicitWidth + Metrics.s2 * 2
                                Layout.preferredHeight: 20
                                radius: Metrics.rPill
                                color: root.deltaInfo ? Theme.withAlpha(root.deltaInfo.color, 0.16) : "transparent"
                                visible: root.deltaInfo !== null
                                antialiasing: true

                                Ui.Label {
                                    id: deltaLbl
                                    anchors.centerIn: parent
                                    text: root.deltaInfo?.text ?? ""
                                    role: "caption"
                                    numeric: true
                                    color: root.deltaInfo?.color ?? Theme.textSecondary
                                }
                            }
                        }
                    }

                    Ui.Segmented {
                        options: [
                            { label: "Day", value: "day" },
                            { label: "Week", value: "week" }
                        ]
                        current: root.scope
                        onPicked: value => {
                            root.scope = value;
                            if (value === "day" && root.selectedDay < 0)
                                root.selectedDay = root.todayIndex;
                        }
                    }
                }

                Ui.BarChart {
                    Layout.fillWidth: true
                    implicitHeight: 148
                    interactive: true
                    selectedIndex: root.scope === "day" ? root.activeDayIndex : -1
                    values: Sys.FocusTime.week.map(entry => (entry?.total ?? 0) / root.peakSeconds)
                    tints: Sys.FocusTime.week.map((entry, idx) => {
                        if (root.scope === "week")
                            return (entry?.total ?? 0) > 0 ? Theme.accent : Theme.fillTrack;
                        return idx === root.activeDayIndex ? Theme.accent : Theme.fillActive;
                    })
                    yLabels: [root.peakHours + "h", Math.round(root.peakHours / 2) + "h", "0h"]
                    xLabels: Sys.FocusTime.week.map((entry, idx) => ({
                        at: (idx + 0.35) / Math.max(1, Sys.FocusTime.week.length),
                        text: entry?.day ?? ""
                    }))
                    referenceValue: Sys.FocusTime.average > 0 ? Sys.FocusTime.average / root.peakSeconds : -1
                    referenceLabel: "avg"
                    onHoveredIndexChanged: root.hoveredBar = hoveredIndex
                    onBarClicked: index => {
                        if (root.scope === "day" && index === root.selectedDay) {
                            root.selectedDay = root.todayIndex;
                        } else {
                            root.selectedDay = index;
                            root.scope = "day";
                        }
                    }
                }

                Ui.Divider {}

                RowLayout {
                    Layout.fillWidth: true
                    spacing: Metrics.s4

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 1

                        Ui.Label {
                            text: Sys.FocusTime.format(Sys.FocusTime.average)
                            role: "headline"
                            numeric: true
                        }
                        Ui.Label {
                            text: "Daily average"
                            role: "caption"
                        }
                    }

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 1

                        Ui.Label {
                            text: Sys.FocusTime.format(Sys.FocusTime.yesterday)
                            role: "headline"
                            numeric: true
                        }
                        Ui.Label {
                            text: "Yesterday"
                            role: "caption"
                        }
                    }

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 1

                        Ui.Label {
                            text: Sys.FocusTime.format(Sys.FocusTime.weekTotal)
                            role: "headline"
                            numeric: true
                        }
                        Ui.Label {
                            text: "This week"
                            role: "caption"
                        }
                    }

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 1
                        visible: Sys.FocusTime.current !== ""

                        Ui.Label {
                            text: Sys.FocusTime.current
                            role: "headline"
                            color: Theme.accent
                            elide: Text.ElideRight
                            Layout.fillWidth: true
                        }
                        Ui.Label {
                            text: "Active now"
                            role: "caption"
                        }
                    }
                }
            }
        }

        // ── Monthly Heatmap ────────────────────────────────────────────────
        ColumnLayout {
            Layout.fillWidth: true
            visible: Sys.FocusTime.month.length > 0
            spacing: Metrics.s1

            RowLayout {
                Layout.fillWidth: true
                Layout.leftMargin: Metrics.s3
                Layout.rightMargin: Metrics.s2

                Ui.Label {
                    Layout.fillWidth: true
                    text: "This Month"
                    role: "section"
                }

                Ui.Label {
                    text: root.hoveredMonthDay ? (root.formatShortDate(root.hoveredMonthDay.date) + " · " + Sys.FocusTime.format(root.hoveredMonthDay.total || 0)) : ""
                    role: "caption"
                    numeric: true
                    color: Theme.textSecondary
                    visible: text !== ""
                }
            }

            Ui.Card {
                Layout.fillWidth: true
                implicitHeight: monthCol.implicitHeight + Metrics.s3 * 2

                ColumnLayout {
                    id: monthCol
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.top: parent.top
                    anchors.margins: Metrics.s3
                    spacing: Metrics.s1

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 4

                        Repeater {
                            model: ["M", "T", "W", "T", "F", "S", "S"]

                            Ui.Label {
                                required property string modelData
                                Layout.fillWidth: true
                                Layout.preferredWidth: 1
                                horizontalAlignment: Text.AlignHCenter
                                text: modelData
                                role: "section"
                                color: Theme.textQuaternary
                            }
                        }
                    }

                    Grid {
                        Layout.fillWidth: true
                        columns: 7
                        spacing: 4

                        // Keyed on count, never the array ([[quickshell]]).
                        Repeater {
                            model: Sys.FocusTime.month.length

                            Item {
                                id: dayCell
                                required property int index
                                readonly property var entry: Sys.FocusTime.month[dayCell.index]

                                width: Math.max(12, (parent.width - 4 * 6) / 7)
                                height: 22

                                Rectangle {
                                    anchors.fill: parent
                                    radius: 5
                                    visible: dayCell.entry !== null && dayCell.entry !== undefined
                                    color: root.monthCellColor(dayCell.entry)
                                    border.width: dayCell.entry?.is_target ? 1.5 : 0
                                    border.color: dayCell.entry?.is_target ? Theme.text : "transparent"
                                    antialiasing: true

                                    Behavior on color {
                                        Ui.Tint {}
                                    }

                                    MouseArea {
                                        anchors.fill: parent
                                        hoverEnabled: true
                                        onEntered: root.hoveredMonthDay = dayCell.entry
                                        onExited: {
                                            if (root.hoveredMonthDay === dayCell.entry)
                                                root.hoveredMonthDay = null;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // ── Most Used Apps ─────────────────────────────────────────────────
        Ui.Group {
            title: root.scope === "week" ? "Most Used · This Week" : (root.activeDayIndex === root.todayIndex ? "Most Used · Today" : "Most Used · " + (root.activeDay?.day ?? ""))
            footnote: Sys.FocusTime.stale ? "Tracker offline" : ""

            // Keyed on the visible count, never the array ([[quickshell]]).
            Repeater {
                model: Math.min(root.activeApps.length, root.showAllApps ? root.activeApps.length : 6)

                ColumnLayout {
                    id: appRow
                    required property int index
                    readonly property var entry: root.activeApps[appRow.index]

                    Layout.fillWidth: true
                    spacing: 0

                    Ui.Divider {
                        inset: Metrics.rowInset
                        visible: appRow.index > 0
                    }

                    Ui.ListRow {
                        Layout.fillWidth: true
                        leading: Component {
                            Ui.AppIcon {
                                iconName: appRow.entry?.icon ?? ""
                                label: appRow.entry?.name ?? ""
                                size: 22
                            }
                        }
                        title: appRow.entry?.name ?? ""
                        subtitle: Sys.FocusTime.format(appRow.entry?.seconds ?? 0)
                        interactive: false

                        RowLayout {
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: Metrics.s3

                            Ui.Meter {
                                fraction: (appRow.entry?.percent ?? 0) / 100
                            }

                            Ui.Label {
                                text: Math.round(appRow.entry?.percent ?? 0) + "%"
                                role: "caption"
                                numeric: true
                                horizontalAlignment: Text.AlignRight
                                Layout.preferredWidth: Metrics.s8
                            }
                        }
                    }
                }
            }

            Ui.ListRow {
                Layout.fillWidth: true
                visible: root.activeApps.length === 0
                title: "No activity recorded"
                interactive: false
            }

            Ui.Divider {
                inset: Metrics.rowInset
                visible: root.activeApps.length > 6
            }

            Ui.ListRow {
                Layout.fillWidth: true
                visible: root.activeApps.length > 6
                title: root.showAllApps ? "Show less" : "Show all (" + root.activeApps.length + ")"
                onClicked: root.showAllApps = !root.showAllApps
            }
        }
    }
}
