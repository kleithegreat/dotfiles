# Theming

## Intent

- Mutable theme state lives in `desktopctl.db` (`theme_state`,
  `theme_presets`); versioned data lives in `styling/`: scheme catalog, concat
  bases, and `state.json`. Generated outputs carry only theming data, are never
  committed, and never overwrite base config.
- `styling/state.json` is the *only* source of defaults — no compiled
  fallback — so a fresh machine renders what is under review. `theme export`
  prints state back in that format, minus the machine-local wallpaper path.
  Older persisted rows are backfilled from it before validation.
- Each target declares one assembly strategy (`standalone`, `concat`, `hooks`)
  and the `ThemeState` keys it consumes; fanout derives from those keys, never
  from hand-kept lists. Only exception: `wallpaper` leaves `color_scheme`
  fanout when `filter_wallpaper` is false.
- Wallpapers live in the private `wallpapers` repo (a `git+file` input of the
  clone at `~/repos/wallpapers`), never here: they are ~200 MB, not ours to
  publish, and every tracked file is re-copied into the store whenever the
  flake source changes. Home Manager links the input at
  `~/.local/share/wallpapers`, so a stored wallpaper path survives input
  updates.
- Presets are partial patches and runtime state, never in `styling/`. A
  mutation that changes `color_scheme` keeps `dark_hint` unless it sets it.
- `dark_hint` is the browser's polarity and nothing else: a light Helium over
  gruvbox-dark is a look the owner wants, not a mismatch. It reaches Helium
  as the portal's `color-scheme`. Every toolkit and app draws `color_scheme`
  as selected, never its light/dark pair.
- `appearance` is the canonical polarity; variant strings are never
  pattern-matched. App theme names and extension IDs live in scheme data
  (`app_themes`) and every scheme declares them all (only `ktexteditor` and
  `vscode.icon_theme` fall back), so a missing one fails at load.
- All mutations go through the daemon's theme queue ([[desktopctl]]): atomic
  file replacement, persistence only after the required applies succeed,
  upserts of only the changed keys in one transaction.
- A manual `dark_hint` write also upserts `dark_hint_manual_at` in the same
  transaction; it gates the scheduler's catch-up ([[sun-schedule]]). A preset
  carrying `dark_hint` counts as manual.
- A target's `persist` leaves its whole lasting result in place, dconf
  included; `on_apply` only tells running programs. `theme sync`, the
  activation-safe subset, skips `on_apply` and the wallpaper, so state that
  lives only in a hook stays stale after a switch.
- A palette target for one consumer (`quickshell`, `hyprland`, `neovim`)
  emits only the keys that consumer reads; reading a new key means adding it
  to the target in the same change.
- The dimmed foreground ramp is derived by `dim_ramp()`; schemes never author
  it — upstream palettes made secondary text brighter than primary on nord and
  solarized. Never pair fg tiers against bg tiers for a guaranteed gap; the
  ramps are independent.
- Schemes never author the 16 ANSI colours either; they are laid out by role
  from the named colours. Upstream terminal ports are not role-faithful:
  solarized's puts the background in bright black, which blanked htop's
  meter text. Bright black is `comment`, copied from each upstream's own
  style guide, not floored for contrast, so solarized and tokyo-night sit
  near 2.5:1 by design.
- Every Qt app reads one input, `kdeglobals`, through KDE's own platform
  theme, and a scheme change recolors running apps live. It also names the
  widget style, Union, which resolves its stylesheet against that palette on
  every paint; a style that substitutes or caches its own colours freezes apps
  at their startup ones (Kvantum did, and Breeze and its forks keep stale
  toolbars in plain Qt apps).
- `pkgs/union-style/controls.css` is the Qt look, over Breeze's rules: one
  surface, with windows, toolbars, content and the floating title bar in `bg`
  and only popups raised to `bg1`; fills carry shape, hairlines separate, and
  the accent carries meaning (default button, selection, checks, focus). A
  second chrome tone is what made it read as Breeze. It names no scheme colour,
  only roles and alphas over them. Radii scale from `hypr_rounding`, so one
  knob rounds windows and controls.
- GTK takes the scheme as libadwaita's named colours, and the one GTK theme,
  `desktopctl`, takes its adw-gtk3 base from the scheme's appearance. Its
  normal and dark variants are identical, because toolkits pick the variant
  from the portal's `color-scheme`. libadwaita reads that too, so
  `gtk-4.0/gtk.css` pins everything libadwaita varies by appearance to the
  scheme's own.
- Starship keeps gruvbox's powerline *order* with each role resolved from the
  active scheme. The identity plate picks itself against the path plate's
  yellow, because warm hues collide (rose-pine's orange *is* its yellow).
- Text on an accent fill comes from `color::readable_on`, never `fg`, which
  drops light schemes to ~1.6:1.
- Remote SSH sessions follow the client's `color_scheme` without touching the
  remote host's active theme or DB: the `ssh` target writes `SetEnv
  DESKTOPCTL_SCHEME`, the server accepts it alongside `COLORTERM`, and shell
  init runs `desktopctl theme env` to materialize per-scheme files in cache and
  sibling `desktopctl-<scheme>` app themes.
- Every monospace family renders at the same apparent size without moving user
  offsets: `desktopctl` scales `mono_font_size` (plus per-app offsets) by the
  active face's x-height (`OS/2.sxHeight / head.unitsPerEm`) against JetBrains
  Mono (`0.55`). Vectorized pixel fonts snap to integer multiples of their
  native pixel grid (`9.75 pt` / `13 px`, `19.5 pt` / `26 px`) instead of
  scaling continuously to fractional pixels.

## Quirks

### KDE apps paint Breeze over any other platform theme
Under any platform theme but `kde`, `KColorSchemeManager` (KColorScheme)
installs its built-in Breeze Light/Dark palette over the app. That is why
qt6ct + Kvantum left Dolphin's alternate rows Breeze's `247,247,247` and made
every kdeglobals probe look dead, a search that once concluded "needs
upstream". Swapping the platform theme away from `kde` brings it all back.
Running apps re-read kdeglobals only on the `notifyChange`/`refreshFonts`
session-bus signals the `qt` target emits. `QT_STYLE_OVERRIDE` would outrank
the style kdeglobals names.

### A Union stylesheet that fails to load crashes every Qt app
One unresolvable `@import` drops all rules and the widgets dereference the
missing properties. The `qt` target therefore writes `tokens.css` before the
`kdeglobals` key that selects the style; recover by setting
`unionStyle=breeze` there. Radii need an app restart; colours do not.

### In Union CSS the first definition of a variable wins
A later `--x:` is parsed as a property and ignored, so an override placed after
Breeze's rules silently does nothing. Overrides of Breeze's variables belong
in `tokens.css`; `controls.css` can only add new ones or restate rules.

### A Union element's ancestors are the ones it had when polished
KDE widgets moved into a toolbar or painted without a widget do not match
ancestor selectors: Dolphin's path bar is `frame textfield` and its sidebar
rows are a bare `itemviewitem.inside-list`. `QT_LOGGING_RULES=union.query.info=true`
prints what each element matches as.

### Union needs three things a Plasma session gives it
`UNION_FORCE_PLATFORM=plasma`, or it ignores `unionStyle` and KDE icons;
`/share/union` in `pathsToLink`, or its property definitions are missing; and
no style cache, which compares mtimes that never change in the store, so a
rebuild would keep serving the old stylesheet.

### GTK colours need an app restart
GTK loads user CSS and theme files once, so a scheme change reaches GTK apps
only on relaunch.

### libhandy renames a `-dark` theme and follows the portal
A GTK3 app on libhandy (gedit, through tepl) strips `-dark` from
`gtk-theme-name` and sets the dark variant from the portal, i.e. `dark_hint`.
A `desktopctl-dark` theme beside a light `desktopctl` therefore drew gedit
with the light theme's chrome around a dark source view. The theme name must
carry no polarity.

### libadwaita leaks the browser's polarity through any colour gtk.css omits
Its stylesheet changes a set of named colours and `:root` variables under
`@media (prefers-color-scheme: dark)`, and that query follows the portal,
i.e. `dark_hint`. A user `@define-color` outranks both branches, so
`appearance_colors` in `gtk.rs` restates every one of them. After a libadwaita
bump, list the `@media` blocks in its `gtk.css` resource and diff them against
that list; a headless check renders both polarities with
`ADW_DEBUG_COLOR_SCHEME=prefer-light` / `prefer-dark`.

### Neuwaita needs a KDE wrapper theme for symbolic recoloring
KIconThemes recolors only themes with `FollowsColorScheme=true`, and patching
Neuwaita itself would leak Breeze icons into GTK. `pkgs/neuwaita` ships both,
and the `qt` target maps `Neuwaita` to `Neuwaita-KDE` for KDE only. The wrapper
carries Breeze's actions itself: KIconThemes tries a name's generic parts in
the current theme before any inherited one, so an inherited `application-menu`
came out as the `application-x-generic` document.

### App theme names exist only where the app bundles them
bat names are exact bundled names (`base16` otherwise); `ktexteditor` names
were checked against `ksyntaxhighlighter6 --list-themes`. Re-check the bundled
lists on bumps before calling a fallback a bug.

### VS Code-family editors and Zed need exact labels and installed extensions
VS Code and Antigravity reuse their cached theme only when the label matches
`workbench.colorTheme`; a mismatch or a disabled extension silently falls
back. Their theme extensions are installed by hand (Antigravity from Open
VSX); `enable_theme_extensions` removes both the color and icon extensions from
`extensionsIdentifiers/disabled` in `state.vscdb`, which the editor only
re-reads on restart. Zed names a missing theme only in `~/.local/share/zed/logs/Zed.log`
(`theme not found`), and reads `auto_install_extensions` only at startup: the
first switch to a scheme whose extension it lacks shows its default theme
until Zed restarts.
The terminal needs the `... Nerd Font Mono` family first or glyphs are boxes.

### Cozette, TX-02, and Comic Code need normalization and hinting before/after Nerd Font patching
`pkgs.cozette`'s `Cozette` family ships only 13 px and 26 px bitmap strikes
and appears in `Qt.fontFamilies()` with foundry suffixes (`Cozette [PfEd]`),
while `CozetteVector` ships zero line padding (`1.000 * UPM`), `CozetteVectorBold`
as a separate family 17% wider than Regular (`1102` vs `945` units), and no
Nerd Font icons. `pkgs/cozette-nerd-font` unifies both weights under
`CozetteVector`, widens every cell to `1102`, sets `15 px` (`1733 / -630`, an
integer multiple of its 13 px grid) line metrics without changing `f.em`
(`f.ascent`/`f.descent` in FontForge rescale `em`), and patches with
`nerd-font-patcher` — which also replaces the shorter `1.0em` Powerline glyphs.
Because `nerd-font-patcher` leaves a single hinted `.notdef` + `cvt` and
`gasp = 2` on `CozetteVector` (flipping `fonthashint` on while ASCII stays
unhinted), `pkgs/cozette-nerd-font` strips glyph bytecode/tables and sets
`gasp = 15`, and `system/configuration.nix` pins `CozetteVector Nerd Font` to
`rgba=none` so 1 px pixel stems stay monochrome-sharp without RGB fringes.

Raw `TX-02` faces share `fullname = "TX-02"` (collapsing all four weights into
`Regular`), ship `head.flags = 0x0000` (bit 1 cleared despite `hmtx.lsb == xmin`,
causing FontForge/`nerd-font-patcher` to double every glyph's `lsb`), and carry
zero CFF hints with unsorted `BlueValues`; `pkgs/tx-02` fixes `head.flags`,
metadata, and `BlueValues` in `fontTools` and runs `psautohint` before patching.
Raw `Comic Code Ligatures` ships `OS/2.typo = (800, -200, 200)` (`1.20 * UPM`)
alongside `hhea`/`win = (1136, -331)` (`1.467 * UPM`), which `nerd-font-patcher`
otherwise copies across all three tables; `pkgs/comic-code` converts to TrueType,
sets all three vertical metric tables to `900 / -300`, and runs `ttfautohint`
before patching so FreeType hints it like the other TTF monospace fonts rather
than softening rounded strokes with Adobe CFF stem darkening.

### Vicinae needs both appearance slots and a full restart
`vicinae theme set` exits 0 but persists to the store-owned `settings.json`,
and the server never re-reads imports — only a restart applies. Both slots get
the *selected* scheme because vicinae's own light/dark reading disagrees with
everything else. Its custom themes in `~/.local/share/vicinae/themes/`
override packaged ones of the same ID.

### Chromium-family prefs are not live; dark mode rides the portal
A running browser never re-reads `Preferences` and writes its in-memory copy
back over ours, so a per-hint `color_scheme2` was silently reverted. It is
pinned to "Device" (0) and polarity reaches the browser live via the portal's
`color-scheme`, i.e. the gtk target's dconf write. Fonts still need a restart;
only active profiles are patched.

### The SDDM handoff is a hardened two-stage bridge
SDDM can't read the 0700 home, so `sddm.rs` stages both the wallpaper and
generated `theme.conf` (symlinked as `theme.conf.user`) into a tmpfiles-created
`0700 kevin` dir under `/tmp/desktopctl-sddm` and a root unit moves them to
`/var/lib/desktopctl/sddm`. Keep the tmpfiles rule in sync with the staging
path and never relax its mode. Every stage starts that unit, and a few applies
in quick succession hit its start limit: the path unit then sits failed and
SDDM silently stops updating until `systemctl reset-failed`. Staging is
skipped when the installed `theme.conf`, which names the wallpaper, matches.

### SDDM themes must be in `environment.systemPackages`, not `sddm.extraPackages`
`services.displayManager.sddm.extraPackages` extends only the greeter's Qt/QML
plugin search paths, while SDDM resolves themes from
`/run/current-system/sw/share/sddm/themes`. Dropping the theme package from
`systemPackages` leaves the greeter falling back to stock SDDM themes.

### Claude Code's `auto` theme does not follow a scheme switch
It re-checks only on a terminal colour notification Alacritty never sends. The
`claude_code` target writes `~/.claude/themes/desktopctl.json`, which running
sessions re-render from — only while settings select `"custom:desktopctl"`.

### T3 Code shows the published palette only while it is selected
The `t3code` target publishes `desktopctl` into `~/.t3/userdata/themes/`,
which the server watches and streams to clients live, but nothing retints
until that id is chosen in Settings or with `t3 theme set desktopctl`. A file
the server rejects is dropped with only a log warning in
`~/.t3/userdata/logs`, so validate output with `t3 theme set <file>
--base-dir <scratch>` rather than trusting a silent app.

### Tailscale SSH intercepts port 22 before OpenSSH's `AcceptEnv`
Reading `system/users.nix` shows `services.openssh.settings.AcceptEnv` allowing
`COLORTERM` and `DESKTOPCTL_SCHEME`, which looks sufficient until a target has
Tailscale SSH (`RunSSH`) enabled: `tailscaled` handles port 22 on the Tailscale
IP itself, bypasses `sshd`, and drops every client-sent env var not listed under
`acceptEnv` in the tailnet ACL. `hosts/desktop/system.nix` therefore pins
`--ssh=false` in `services.tailscale.extraSetFlags` (keeping MagicDNS) and
authorizes the laptop key for OpenSSH instead.
