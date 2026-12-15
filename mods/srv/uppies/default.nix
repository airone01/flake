{
  config,
  lib,
  pkgs,
  ...
}: let
  cfg = config.services.uppies;

  inherit
    (lib)
    mkEnableOption
    mkIf
    mkOption
    mkPackageOption
    types
    ;

  # IPv6 addresses need brackets before the port.
  host =
    if lib.hasInfix ":" cfg.address
    then "[${cfg.address}]"
    else cfg.address;
in {
  options.services.uppies = {
    enable = mkEnableOption "Uppies, an uptime monitor";

    package = mkPackageOption pkgs "uppies" {};

    user = mkOption {
      type = types.str;
      default = "uppies";
      description = "User account under which Uppies runs.";
    };

    group = mkOption {
      type = types.str;
      default = "uppies";
      description = "Group under which Uppies runs.";
    };

    address = mkOption {
      type = types.str;
      default = "127.0.0.1";
      description = "Address to listen on. Uppies itself listens everywhere by default.";
    };

    port = mkOption {
      type = types.port;
      default = 8080;
      description = "Port to listen on.";
    };
  };

  config = mkIf cfg.enable {
    users.users.${cfg.user} = {
      isSystemUser = true;
      inherit (cfg) group;
      home = "/var/lib/uppies";
    };
    users.groups.${cfg.group} = {};

    systemd.services.uppies = {
      description = "Uppies uptime monitor";
      wantedBy = ["multi-user.target"];
      after = ["network-online.target"];
      wants = ["network-online.target"];
      stopIfChanged = false;

      serviceConfig = {
        ExecStart = lib.concatStringsSep " " [
          (lib.getExe cfg.package)
          "-addr ${host}:${toString cfg.port}"
          "-db %S/uppies/uppies.db"
        ];
        User = cfg.user;
        Group = cfg.group;
        # Uppies does not announce sd_notify.
        Type = "simple";
        Restart = "on-failure";
        RestartSec = 5;

        StateDirectory = "uppies";
        StateDirectoryMode = "0700";
        # The turso backends unpack a native library into the cache.
        CacheDirectory = "uppies";
        Environment = "XDG_CACHE_HOME=%C/uppies";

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
    };
  };
}
