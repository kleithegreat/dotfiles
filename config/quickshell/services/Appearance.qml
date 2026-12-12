pragma Singleton

import QtQuick
import Quickshell.Io

// Theme state, and the only path that changes it ([[quickshell]]).
QtObject {
    id: root

    property var state: ({})
    readonly property var staged: writes.staged

    property var schemes: []
    property var presets: []
    // { name, path, preview_path }; preview_path is null when its preview failed.
    property var wallpapers: []
    // Theme name -> [{ role, path }]
    property var cursorPreviews: ({})
    // Theme name -> [path, ...]
    property var iconPreviews: ({})

    function value(key, fallback) {
        return writes.value(key, state[key] !== undefined ? state[key] : fallback);
    }

    function set(key, next) {
        if (state[key] === next && staged[key] === undefined)
            return;
        writes.set(key, next, ["desktopctl", "theme", "set", key, String(next)]);
    }

    function applyPreset(name) {
        writes.run(["desktopctl", "theme", "preset", name]);
    }

    readonly property WriteQueue _writes: WriteQueue {
        id: writes
        failureText: "Theme change failed"
    }

    // A preset is a partial patch: each aspect is the set of keys it captures.
    readonly property var aspects: [
        { id: "scheme", label: "Color scheme", keys: ["color_scheme"] },
        { id: "dark_hint", label: "Browser polarity", keys: ["dark_hint"] },
        { id: "wallpaper", label: "Wallpaper", keys: ["wallpaper", "filter_wallpaper", "dither_wallpaper"] },
        { id: "icons", label: "Icons", keys: ["icon_theme"] },
        { id: "pointer", label: "Pointer", keys: ["cursor_theme", "cursor_size"] },
        { id: "fonts", label: "Fonts", keys: [
            "system_font",
            "mono_font",
            "font_size",
            "mono_font_size",
            "quickshell_font_size_offset",
            "gtk_font_size_offset",
            "qt_font_size_offset",
            "alacritty_mono_font_size_offset",
            "ghostty_mono_font_size_offset",
            "gtk_mono_font_size_offset",
            "neovide_mono_font_size_offset",
            "qt_mono_font_size_offset",
            "vscode_mono_font_size_offset",
            "zed_mono_font_size_offset"
        ] },
        { id: "windows", label: "Window look", keys: ["hypr_gaps_in", "hypr_gaps_out", "hypr_border_size", "hypr_rounding", "hypr_blur_enabled", "hypr_blur_size", "hypr_blur_passes", "hypr_animations_enabled"] }
    ]

    function savePreset(name, aspectIds) {
        const patch = {};
        for (let i = 0; i < aspects.length; i++) {
            if (aspectIds.indexOf(aspects[i].id) < 0)
                continue;
            const keys = aspects[i].keys;
            for (let k = 0; k < keys.length; k++) {
                const current = value(keys[k], undefined);
                if (current !== undefined)
                    patch[keys[k]] = current;
            }
        }

        if (Object.keys(patch).length === 0) {
            Toast.warning("Choose at least one thing to save");
            return false;
        }

        writes.run(["desktopctl", "theme", "save-preset", name, JSON.stringify(patch)]);
        return true;
    }

    function deletePreset(name) {
        writes.run(["desktopctl", "theme", "delete-preset", name]);
    }

    function refresh() {
        status.trigger();
    }

    function _previewMap(list) {
        const map = {};
        for (let i = 0; i < list.length; i++)
            map[list[i].name] = list[i].previews || [];
        return map;
    }

    property bool _schemesLoaded: false
    property bool _presetsLoaded: false
    property bool _wallpapersLoaded: false
    property bool _cursorsLoaded: false
    property bool _iconsLoaded: false

    function ensureSchemes() {
        if (!_schemesLoaded && !schemeList.running)
            schemeList.running = true;
    }

    function ensurePresets() {
        if (!_presetsLoaded && !presetList.running)
            presetList.running = true;
    }

    function ensureWallpapers(force) {
        if ((force || !_wallpapersLoaded) && !wallpaperList.running)
            wallpaperList.running = true;
    }

    function ensureCursors() {
        if (!_cursorsLoaded && !cursorList.running)
            cursorList.running = true;
    }

    function ensureIcons() {
        if (!_iconsLoaded && !iconList.running)
            iconList.running = true;
    }

    function _ingestState(next) {
        state = next;
        writes.settle(next);
    }

    Component.onCompleted: {
        if (!Desktopctl.ready)
            refresh();
    }

    readonly property Connections _events: Connections {
        target: Desktopctl
        function onThemeChanged(state, changedKeys) {
            root._ingestState(state);
        }
        function onPresetsChanged(presets) {
            root.presets = presets;
            root._presetsLoaded = true;
        }
    }

    readonly property JsonCommand _status: JsonCommand {
        id: status
        command: ["desktopctl", "theme", "status", "--json"]
        onParsed: data => root._ingestState(data)
    }

    readonly property Process _schemeList: Process {
        id: schemeList
        command: ["desktopctl", "theme", "list-schemes"]
        stdout: StdioCollector {
            onStreamFinished: {
                root.schemes = this.text.split("\n").map(line => line.trim()).filter(line => line !== "").map(path => ({ name: path.replace(/^.*\//, "").replace(/\.json$/, ""), path: path }));
                root._schemesLoaded = root.schemes.length > 0;
            }
        }
    }

    readonly property Process _presetList: Process {
        id: presetList
        command: ["desktopctl", "theme", "list-presets"]
        stdout: StdioCollector {
            onStreamFinished: {
                root.presets = this.text.split("\n").map(line => line.trim()).filter(line => line !== "");
                root._presetsLoaded = true;
            }
        }
    }

    // JSON carries the cached preview; plain text would make the picker decode originals.
    readonly property JsonCommand _wallpaperList: JsonCommand {
        id: wallpaperList
        command: ["desktopctl", "theme", "list-wallpapers", "--json"]
        onParsed: data => {
            root.wallpapers = data;
            root._wallpapersLoaded = true;
        }
        onFailed: root.wallpapers = []
    }

    readonly property JsonCommand _cursorList: JsonCommand {
        id: cursorList
        command: ["desktopctl", "theme", "list-cursors", "--json"]
        onParsed: data => {
            root.cursorPreviews = root._previewMap(data);
            root._cursorsLoaded = true;
        }
        onFailed: root.cursorPreviews = ({})
    }

    readonly property JsonCommand _iconList: JsonCommand {
        id: iconList
        command: ["desktopctl", "theme", "list-icons", "--json"]
        onParsed: data => {
            root.iconPreviews = root._previewMap(data);
            root._iconsLoaded = true;
        }
        onFailed: root.iconPreviews = ({})
    }
}
