{
  config,
  lib,
  pkgs,
  ...
}: let
  cfg = config.services.searchix;

  defaultServiceConfig = {
    User = cfg.user;
    Group = cfg.group;
    ReadWritePaths = [cfg.homeDir];
    StateDirectory = mkIf (cfg.homeDir == "/var/lib/searchix") ["searchix"];
    StateDirectoryMode = "0700";
    Restart = "on-failure";
    Type = "notify";
    NotifyAccess = "main";
    WatchdogSec = "60";

    CacheDirectory = "uppies";
    CapabilityBoundingSet = "";
    DeviceAllow = "";
    LockPersonality = true;
    MemoryDenyWriteExecute = true;
    NoNewPrivileges = true;
    PrivateDevices = true;
    PrivateMounts = true;
    PrivateTmp = true;
    PrivateUsers = true;
    ProtectClock = true;
    ProtectHome = true;
    ProtectHostname = true;
    ProtectSystem = "strict";
    ProtectControlGroups = true;
    ProtectKernelLogs = true;
    ProtectKernelModules = true;
    ProtectKernelTunables = true;
    RestrictAddressFamilies = [
      "AF_UNIX"
      "AF_INET"
      "AF_INET6"
    ];
    RestrictNamespaces = true;
    RestrictRealtime = true;
    RestrictSUIDSGID = true;
    SystemCallArchitectures = "native";
    SystemCallFilter = [
      "@system-service"
      "~@privileged @setuid @keyring"
    ];
    UMask = "0066";
  };

  inherit
    (lib)
    mkEnableOption
    mkIf
    mkOption
    mkPackageOption
    types
    ;
in {
  options.services.uppies = {
    enable = mkEnableOption "Searchix options search";

    user = mkOption {
      type = types.str;
      default = "uppies";
      description = "User account under which uppies runs.";
    };

    group = mkOption {
      type = types.str;
      default = "uppies";
      description = "Group under which uppies runs.";
    };

    homeDir = mkOption {
      type = types.path;
      default = "/var/lib/uppies";
      description = "Home directory for uppies user";
    };

    dataDir = mkOption {
      type = types.path;
      default = "/var/lib/uppies";
      description = "Home directory for uppies user";
    };

    package = mkPackageOption pkgs "uppies" {};

    address = mkOption {
      type = types.str;
      description = "Address to listen on";
      default = "localhost";
    };

    port = mkOption {
      type = types.port;
      description = "Port to listen on";
      default = 8080;
    };
  };

  config = mkIf cfg.enable {
    systemd.services.uppies = {
      description = "Uppies uptime monitoring service";
      wantedBy = ["multi-user.target"];
      stopIfChanged = false;
      serviceConfog =
        defaultServiceConfig
        // {
          ExecStart = "${lib.getExe cfg.package} -addr ${cfg.address} -db %S/uppies/uppies.db";
        };
    };
  };
}
