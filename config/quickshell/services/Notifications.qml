pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Services.Notifications
import qs

// Unified notification store shared by popup banners and the Notification Center drawer.
QtObject {
    id: root

    property bool dnd: false
    property bool drawerOpen: false

    onDrawerOpenChanged: {
        if (drawerOpen)
            revision++;
    }

    readonly property int historyLimit: 200
    readonly property int bannerLimit: 4
    readonly property int defaultDwell: 5000
    readonly property int lowDwell: 3500
    readonly property int minDwell: 1500
    readonly property int maxDwell: 30000
    readonly property int unhoverGrace: 1200

    property int revision: 0
    property var groups: []
    property bool hasCritical: false

    readonly property int historyCount: _order.length

    readonly property ListModel bannerModel: ListModel {
        id: bannerList
    }

    property int _nextId: 1
    property var _records: ({})
    property var _order: []
    property var _bannerTimers: ({})
    property var _closingAt: ({})

    function toggleDnd() {
        dnd = !dnd;
        if (dnd) {
            const ids = [];
            for (let i = 0; i < bannerList.count; i++) {
                const row = bannerList.get(i);
                if (!row.closing)
                    ids.push(row.entryId);
            }
            for (let i = 0; i < ids.length; i++)
                retireBanner(ids[i]);
        }
    }

    function recordFor(entryId, _rev) {
        return _records[entryId] ?? null;
    }

    function ageFor(entryId, _rev) {
        const rec = _records[entryId];
        return rec ? ageLabel(rec.createdAt) : "";
    }

    function ageLabel(createdAt) {
        const age = Math.max(0, Date.now() - createdAt);
        if (age < 60000)
            return "now";
        if (age < 3600000)
            return Math.floor(age / 60000) + "m";
        if (age < 86400000)
            return Math.floor(age / 3600000) + "h";
        return Math.floor(age / 86400000) + "d";
    }

    function setBannerPaused(entryId, paused) {
        const timer = _bannerTimers[entryId];
        if (!timer)
            return;

        const now = Date.now();
        if (paused && !timer.paused) {
            const remaining = Math.max(0, timer.deadline - now);
            timer.paused = true;
            timer.remaining = remaining;
            timer.deadline = 0;
            _setBannerRowProps(entryId, { paused: true, remaining: remaining });
            _arm();
        } else if (!paused && timer.paused) {
            const remaining = Math.max(timer.remaining, unhoverGrace);
            timer.paused = false;
            timer.remaining = remaining;
            timer.deadline = now + remaining;
            _setBannerRowProps(entryId, { paused: false, remaining: remaining });
            _arm();
        }
    }

    function invokeDefault(entryId) {
        const rec = _records[entryId];
        if (!rec || !rec.live)
            return false;
        const action = _findLiveAction(rec.live, "default");
        if (!action)
            return false;
        action.invoke();
        retireBanner(entryId);
        if (!rec.resident)
            dismissEntry(entryId);
        return true;
    }

    function invokeAction(entryId, identifier) {
        const rec = _records[entryId];
        if (!rec || !rec.live)
            return;
        const action = _findLiveAction(rec.live, identifier);
        if (action)
            action.invoke();
        retireBanner(entryId);
        if (!rec.resident)
            dismissEntry(entryId);
    }

    function retireBanner(entryId) {
        if (_bannerTimers[entryId] !== undefined) {
            const nextTimers = Object.assign({}, _bannerTimers);
            delete nextTimers[entryId];
            _bannerTimers = nextTimers;
        }
        const idx = _findBannerIndex(entryId);
        if (idx < 0)
            return;
        if (!bannerList.get(idx).closing) {
            bannerList.setProperty(idx, "closing", true);
            bannerList.setProperty(idx, "paused", false);
            const nextClosing = Object.assign({}, _closingAt);
            nextClosing[entryId] = Date.now() + Motion.quick;
            _closingAt = nextClosing;
            _arm();
        }
    }

    function dismissEntry(entryId) {
        _dismissOne(entryId);
        _rebuild();
    }

    function dismissGroup(appKey) {
        const copy = _order.slice();
        for (let i = 0; i < copy.length; i++) {
            const rec = _records[copy[i]];
            if (rec && rec.appKey === appKey)
                _dismissOne(copy[i]);
        }
        _rebuild();
    }

    function clearHistory() {
        const copy = _order.slice();
        for (let i = 0; i < copy.length; i++)
            _dismissOne(copy[i]);
        _rebuild();
    }

    function _dismissOne(entryId) {
        const orderIdx = _order.indexOf(entryId);
        if (orderIdx >= 0) {
            const nextOrder = _order.slice();
            nextOrder.splice(orderIdx, 1);
            _order = nextOrder;
        }

        const rec = _records[entryId];
        const live = rec ? rec.live : null;
        if (rec)
            rec.live = null;

        if (_findBannerIndex(entryId) >= 0) {
            retireBanner(entryId);
        } else if (rec) {
            const nextRecords = Object.assign({}, _records);
            delete nextRecords[entryId];
            _records = nextRecords;
        }

        if (live)
            live.dismiss();
    }

    function _findLiveAction(notification, identifier) {
        const actions = notification.actions;
        if (!actions)
            return null;
        for (let i = 0; i < actions.length; i++) {
            if (actions[i] && actions[i].identifier === identifier)
                return actions[i];
        }
        return null;
    }

    function _findBannerIndex(entryId) {
        for (let i = 0; i < bannerList.count; i++) {
            if (bannerList.get(i).entryId === entryId)
                return i;
        }
        return -1;
    }

    function _setBannerRowProps(entryId, props) {
        const idx = _findBannerIndex(entryId);
        if (idx < 0)
            return;
        for (const key in props)
            bannerList.setProperty(idx, key, props[key]);
    }

    function _cleanText(raw) {
        if (!raw)
            return "";
        return String(raw)
            .replace(/<br\s*\/?>/gi, "\n")
            .replace(/<\/p>/gi, "\n")
            .replace(/<[^>]+>/g, "")
            .replace(/&amp;/g, "&")
            .replace(/&lt;/g, "<")
            .replace(/&gt;/g, ">")
            .replace(/&quot;/g, "\"")
            .replace(/&#39;/g, "'")
            .replace(/&apos;/g, "'")
            .replace(/\n{3,}/g, "\n\n")
            .trim();
    }

    function _normalizeImage(raw) {
        const value = String(raw || "").trim();
        if (value === "")
            return "";
        if (value.charAt(0) === "/")
            return "file://" + value;
        return value;
    }

    function _desktopEntry(notification) {
        const de = String(notification.desktopEntry || "").trim();
        if (de !== "") {
            const exact = DesktopEntries.byId(de);
            if (exact)
                return exact;
            const byDesktop = DesktopEntries.heuristicLookup(de);
            if (byDesktop)
                return byDesktop;
        }
        const appName = String(notification.appName || "").trim();
        if (appName !== "")
            return DesktopEntries.heuristicLookup(appName);
        return null;
    }

    function _resolveAppIcon(notification, entry) {
        const appIcon = String(notification.appIcon || "").trim();
        if (appIcon !== "")
            return appIcon;
        const entryIcon = entry ? String(entry.icon || "").trim() : "";
        if (entryIcon !== "")
            return entryIcon;
        return String(notification.desktopEntry || "").trim();
    }

    function _resolveAppName(notification, entry) {
        const appName = String(notification.appName || "").trim();
        if (appName !== "")
            return appName;
        const entryName = entry ? String(entry.name || "").trim() : "";
        if (entryName !== "")
            return entryName;
        return "Notification";
    }

    function _extractActions(notification) {
        const raw = notification.actions;
        let hasDefault = false;
        const list = [];
        if (raw) {
            for (let i = 0; i < raw.length; i++) {
                const action = raw[i];
                if (!action)
                    continue;
                if (action.identifier === "default") {
                    hasDefault = true;
                    continue;
                }
                const label = String(action.text || "").trim();
                if (label !== "")
                    list.push({ identifier: action.identifier, text: label });
            }
        }
        return { hasDefault: hasDefault, list: list };
    }

    function _extractProgress(notification) {
        const hints = notification.hints;
        const value = hints ? hints["value"] : undefined;
        if (typeof value === "number" && isFinite(value) && value >= 0 && value <= 100)
            return value / 100;
        return -1;
    }

    function _computeDwell(notification) {
        if (notification.urgency === NotificationUrgency.Critical || notification.expireTimeout === 0)
            return 0;
        if (notification.expireTimeout > 0)
            return Math.max(minDwell, Math.min(maxDwell, Math.round(notification.expireTimeout * 1000)));
        if (notification.urgency === NotificationUrgency.Low)
            return lowDwell;
        return defaultDwell;
    }

    function _populateRecord(rec, notification) {
        const entry = _desktopEntry(notification);
        const appName = _resolveAppName(notification, entry);
        const appKey = String(notification.desktopEntry || appName).trim().toLowerCase() || "notification";
        const parsedActions = _extractActions(notification);

        rec.notifId = notification.id;
        rec.appKey = appKey;
        rec.appName = appName;
        rec.appIcon = _resolveAppIcon(notification, entry);
        rec.image = _normalizeImage(notification.image);
        rec.summary = _cleanText(notification.summary);
        rec.body = _cleanText(notification.body);
        rec.urgency = notification.urgency;
        rec.progress = _extractProgress(notification);
        rec.resident = !!notification.resident;
        rec.transient = !!notification.transient;
        rec.hasDefaultAction = parsedActions.hasDefault;
        rec.actions = parsedActions.list;
    }

    function _findEntryIdByNotifId(notifId) {
        for (const id in _records) {
            if (_records[id].notifId === notifId)
                return _records[id].entryId;
        }
        return -1;
    }

    function _wireNotification(entryId, notification) {
        const refresh = function() {
            const current = _records[entryId];
            if (!current || current.live !== notification)
                return;
            _populateRecord(current, notification);
            _rebuild();
        };

        notification.summaryChanged.connect(refresh);
        notification.bodyChanged.connect(refresh);
        notification.imageChanged.connect(refresh);
        notification.actionsChanged.connect(refresh);
        notification.hintsChanged.connect(refresh);
        notification.closed.connect(function(reason) {
            const current = _records[entryId];
            if (!current || current.live !== notification)
                return;
            current.live = null;
            if (reason === NotificationCloseReason.CloseRequested) {
                const idx = _order.indexOf(entryId);
                if (idx >= 0) {
                    const nextOrder = _order.slice();
                    nextOrder.splice(idx, 1);
                    _order = nextOrder;
                }
                if (_findBannerIndex(entryId) >= 0) {
                    retireBanner(entryId);
                } else {
                    const nextRecords = Object.assign({}, _records);
                    delete nextRecords[entryId];
                    _records = nextRecords;
                }
                _rebuild();
            }
        });
    }

    function _receive(notification) {
        let entryId = _findEntryIdByNotifId(notification.id);
        let rec = entryId >= 0 ? _records[entryId] : null;
        const isNewLive = !rec || rec.live !== notification;

        if (!rec) {
            entryId = _nextId++;
            rec = {
                entryId: entryId,
                notifId: notification.id,
                live: notification,
                appKey: "",
                appName: "",
                appIcon: "",
                image: "",
                summary: "",
                body: "",
                urgency: NotificationUrgency.Normal,
                progress: -1,
                resident: false,
                transient: false,
                createdAt: Date.now(),
                hasDefaultAction: false,
                actions: []
            };
            const nextRecords = Object.assign({}, _records);
            nextRecords[entryId] = rec;
            _records = nextRecords;
        } else {
            rec.live = notification;
            rec.createdAt = Date.now();
        }

        _populateRecord(rec, notification);

        if (isNewLive)
            _wireNotification(entryId, notification);

        if (!rec.transient) {
            notification.tracked = true;
            const nextOrder = _order.filter(id => id !== entryId);
            nextOrder.unshift(entryId);
            while (nextOrder.length > historyLimit) {
                const evictedId = nextOrder.pop();
                const evicted = _records[evictedId];
                if (evicted) {
                    const evictedLive = evicted.live;
                    evicted.live = null;
                    if (_findBannerIndex(evictedId) < 0) {
                        const pruned = Object.assign({}, _records);
                        delete pruned[evictedId];
                        _records = pruned;
                    }
                    if (evictedLive)
                        evictedLive.expire();
                }
            }
            _order = nextOrder;
        }

        if (!dnd && !drawerOpen && !notification.lastGeneration) {
            if (rec.transient)
                notification.tracked = true;

            const dwell = _computeDwell(notification);
            const existingIdx = _findBannerIndex(entryId);
            if (existingIdx > 0) {
                bannerList.move(existingIdx, 0, 1);
                bannerList.setProperty(0, "closing", false);
                bannerList.setProperty(0, "dwell", dwell);
                bannerList.setProperty(0, "remaining", dwell);
                bannerList.setProperty(0, "paused", false);
            } else if (existingIdx === 0) {
                bannerList.setProperty(0, "closing", false);
                bannerList.setProperty(0, "dwell", dwell);
                bannerList.setProperty(0, "remaining", dwell);
                bannerList.setProperty(0, "paused", false);
            } else {
                bannerList.insert(0, {
                    entryId: entryId,
                    closing: false,
                    dwell: dwell,
                    remaining: dwell,
                    paused: false
                });
            }

            if (_closingAt[entryId] !== undefined) {
                const nextClosing = Object.assign({}, _closingAt);
                delete nextClosing[entryId];
                _closingAt = nextClosing;
            }

            const nextTimers = Object.assign({}, _bannerTimers);
            if (dwell > 0) {
                nextTimers[entryId] = {
                    dwell: dwell,
                    remaining: dwell,
                    deadline: Date.now() + dwell,
                    paused: false
                };
            } else {
                delete nextTimers[entryId];
            }
            _bannerTimers = nextTimers;

            let activeCount = 0;
            const overflow = [];
            for (let i = 0; i < bannerList.count; i++) {
                const row = bannerList.get(i);
                if (row.closing)
                    continue;
                activeCount++;
                if (activeCount > bannerLimit)
                    overflow.push(row.entryId);
            }
            for (let i = 0; i < overflow.length; i++)
                retireBanner(overflow[i]);

            _arm();
        }

        _rebuild();
    }

    function _rebuild() {
        const byApp = {};
        const nextGroups = [];
        let critical = false;

        for (let i = 0; i < _order.length; i++) {
            const entryId = _order[i];
            const rec = _records[entryId];
            if (!rec)
                continue;
            if (rec.urgency === NotificationUrgency.Critical)
                critical = true;
            let group = byApp[rec.appKey];
            if (!group) {
                group = {
                    appKey: rec.appKey,
                    appName: rec.appName,
                    appIcon: rec.appIcon,
                    newestAt: rec.createdAt,
                    entryIds: []
                };
                byApp[rec.appKey] = group;
                nextGroups.push(group);
            }
            if (rec.createdAt > group.newestAt)
                group.newestAt = rec.createdAt;
            if (group.appIcon === "" && rec.appIcon !== "")
                group.appIcon = rec.appIcon;
            group.entryIds.push(entryId);
        }

        nextGroups.sort(function(a, b) {
            return b.newestAt - a.newestAt;
        });

        hasCritical = critical;
        groups = nextGroups;
        revision++;
    }

    function _arm() {
        let soonest = -1;
        for (const id in _bannerTimers) {
            const timer = _bannerTimers[id];
            if (timer && !timer.paused && (soonest < 0 || timer.deadline < soonest))
                soonest = timer.deadline;
        }
        for (const id in _closingAt) {
            const due = _closingAt[id];
            if (due !== undefined && (soonest < 0 || due < soonest))
                soonest = due;
        }
        if (soonest < 0) {
            tick.stop();
            return;
        }
        tick.interval = Math.max(50, soonest - Date.now());
        tick.restart();
    }

    function _sweep() {
        const now = Date.now();

        const expiredIds = [];
        for (const id in _bannerTimers) {
            const timer = _bannerTimers[id];
            if (timer && !timer.paused && timer.deadline <= now)
                expiredIds.push(Number(id));
        }
        for (let i = 0; i < expiredIds.length; i++)
            retireBanner(expiredIds[i]);

        let closingChanged = false;
        let recordsChanged = false;
        const nextClosing = Object.assign({}, _closingAt);
        const nextRecords = Object.assign({}, _records);

        for (let i = bannerList.count - 1; i >= 0; i--) {
            const row = bannerList.get(i);
            if (!row.closing)
                continue;
            const due = nextClosing[row.entryId];
            if (due === undefined || due <= now) {
                const entryId = row.entryId;
                bannerList.remove(i);
                delete nextClosing[entryId];
                closingChanged = true;

                if (_order.indexOf(entryId) < 0) {
                    const rec = nextRecords[entryId];
                    if (rec) {
                        const live = rec.live;
                        rec.live = null;
                        delete nextRecords[entryId];
                        recordsChanged = true;
                        if (live)
                            live.expire();
                    }
                }
            }
        }

        if (closingChanged)
            _closingAt = nextClosing;
        if (recordsChanged)
            _records = nextRecords;

        _arm();
    }

    readonly property NotificationServer _server: NotificationServer {
        id: server
        keepOnReload: true
        persistenceSupported: true
        bodySupported: true
        bodyMarkupSupported: false
        bodyImagesSupported: false
        imageSupported: true
        actionsSupported: true
        inlineReplySupported: false
        onNotification: notification => root._receive(notification)
    }

    readonly property Timer _tick: Timer {
        id: tick
        onTriggered: root._sweep()
    }

    readonly property Timer _restamper: Timer {
        interval: 30000
        running: root.drawerOpen && root.historyCount > 0
        repeat: true
        onTriggered: root.revision++
    }
}
