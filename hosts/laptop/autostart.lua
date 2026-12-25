local exec = require("./session").exec

local function syncLid()
    exec("desktopctl hypr lid-switch sync --internal eDP-1")
end

hl.on("hyprland.start", syncLid)
-- A reload re-enables the panel under a shut lid.
hl.on("config.reloaded", syncLid)
