{ lib, pkgs, ... }:

let
  magnitude = lib.getExe pkgs.magnitude;
in
{
  home.packages = [ pkgs.magnitude ];

  # Started on demand by the launcher entry, never at login.
  # Not `magnitude.service`: Magnitude claims that name, see docs/nix.md.
  systemd.user.services.magnitude-serve = {
    Unit.Description = "Magnitude local inference server and app";
    Service = {
      ExecStart = "${magnitude} serve";
      # Holds `systemctl start` until the server answers.
      ExecStartPost = "${lib.getExe pkgs.curl} --silent --fail --output /dev/null --retry 60 --retry-delay 1 --retry-connrefused http://127.0.0.1:10100/health";
      Restart = "on-failure";
      RestartSec = 5;
    };
  };

  systemd.user.services.magnitude-tray = {
    Unit = {
      Description = "Magnitude tray icon";
      BindsTo = [ "magnitude-serve.service" ];
      After = [ "magnitude-serve.service" ];
    };
    Service.ExecStart = lib.getExe pkgs.magnitude-tray;
    Install.WantedBy = [ "magnitude-serve.service" ];
  };

  xdg.desktopEntries.magnitude = {
    name = "Magnitude";
    genericName = "Local AI";
    icon = "magnitude";
    exec = toString (
      pkgs.writeShellScript "magnitude-open" /* bash */ ''
        systemctl --user start magnitude-serve.service
        exec ${magnitude} app open
      ''
    );
    categories = [
      "Development"
      "Utility"
    ];
  };
}
