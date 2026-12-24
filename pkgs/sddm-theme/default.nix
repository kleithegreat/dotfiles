{ lib, runCommandLocal, wallpapers }:

let
  themeDir = "/var/lib/desktopctl/sddm";
in
runCommandLocal "sddm-theme" {
  passthru = {
    inherit themeDir;
  };
  meta = {
    description = "Minimal Qt6 SDDM theme synced with desktopctl";
    platforms = lib.platforms.linux;
  };
} /* bash */ ''
  dir="$out/share/sddm/themes/desktopctl"
  install -D --mode=0644 ${./metadata.desktop} "$dir/metadata.desktop"
  install -D --mode=0644 ${./Main.qml} "$dir/Main.qml"
  install -D --mode=0644 ${./theme.conf} "$dir/theme.conf"
  # What a machine shows until desktopctl first writes `theme.conf.user`.
  substituteInPlace "$dir/theme.conf" --subst-var-by background ${wallpapers}/lmao.png
  ln --symbolic ${themeDir}/theme.conf "$dir/theme.conf.user"
''
