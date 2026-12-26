# ft_alive as a NixOS service. Hosts set the options; see mods/srv/ft_alive.nix
# for Hercules. The program itself is pkgs/ft_alive.
#
# The 42 API cannot rotate an application secret, and those secrets rotate often,
# so this service is built to run without one: it boots, serves, and waits. Set
# adminTokenFile to enable POST /admin/credentials, push the current secret there
# (it persists in credentialsStore across restarts), and re-push when it rotates.
{
  config,
  lib,
  pkgs,
  ...
}: let
  cfg = config.services.ft_alive;
  inherit (lib) mkOption types;
in {
  options.services.ft_alive = {
    enable = lib.mkEnableOption "ft_alive, the 42 campus infrastructure monitor";

    package = mkOption {
      type = types.package;
      default = pkgs.ft_alive;
      defaultText = lib.literalExpression "pkgs.ft_alive";
      description = "The ft_alive package to run.";
    };

    listen = mkOption {
      type = types.str;
      default = "127.0.0.1:9142";
      description = "Address to serve /metrics, /status and the admin endpoint on.";
    };

    clientId = mkOption {
      type = types.str;
      default = "";
      description = ''
        The 42 OAuth application UID. Not a secret. May be left empty and pushed
        together with the secret to the admin endpoint.
      '';
    };

    clientSecretFile = mkOption {
      type = types.nullOr types.path;
      default = null;
      description = ''
        Optional file seeding the 42 application secret at boot. Usually left
        null: push the secret to the admin endpoint instead, since it rotates
        often and a value in credentialsStore takes precedence over this seed.
      '';
    };

    adminTokenFile = mkOption {
      type = types.nullOr types.path;
      default = null;
      description = ''
        File holding the bearer token that guards POST /admin/credentials.
        Without it the admin endpoint is not served and the secret can only be
        provided through clientSecretFile.
      '';
    };

    credentialsStore = mkOption {
      type = types.nullOr types.str;
      default = "/var/lib/ft_alive/credentials.json";
      description = ''
        Where a secret pushed at runtime is persisted (mode 0600), so it survives
        restarts. Null disables persistence. The default lives in the service's
        StateDirectory.
      '';
    };

    campuses = mkOption {
      type = types.listOf types.ints.positive;
      default = [];
      example = [1 7 21];
      description = ''
        Campus IDs to watch. Empty watches every campus the API lists, including
        closed or future ones that always answer 502 — pin this to avoid that
        noise.
      '';
    };

    interval = mkOption {
      type = types.str;
      default = "5m";
      description = "How often to poll each campus (a Go duration).";
    };

    minActive = mkOption {
      type = types.ints.positive;
      default = 1;
      description = "Active sessions at or above which a campus counts as up.";
    };

    activeStart = mkOption {
      type = types.ints.between 0 23;
      default = 8;
      description = "First local hour a campus is expected to be busy.";
    };

    activeEnd = mkOption {
      type = types.ints.between 0 24;
      default = 23;
      description = "Local hour (exclusive) a campus stops being expected busy.";
    };

    rate = mkOption {
      type = types.ints.positive;
      default = 2;
      description = "Maximum API requests per second (42 allows about two).";
    };

    extraArgs = mkOption {
      type = types.listOf types.str;
      default = [];
      description = "Extra arguments appended to the ft_alive command line.";
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = cfg.clientSecretFile != null || cfg.adminTokenFile != null;
        message = ''
          services.ft_alive needs a way to obtain the 42 secret: set
          clientSecretFile (a seed) or adminTokenFile (to push one at runtime).
        '';
      }
    ];

    systemd.services.ft_alive = {
      description = "ft_alive 42 campus infrastructure monitor";
      wantedBy = ["multi-user.target"];
      wants = ["network-online.target"];
      after = ["network-online.target"];

      # Secret files are given to the credential FILE env vars, which the program
      # reads; %d is systemd's per-service credentials directory.
      environment =
        lib.optionalAttrs (cfg.adminTokenFile != null) {
          FT_ALIVE_ADMIN_TOKEN_FILE = "%d/admin_token";
        }
        // lib.optionalAttrs (cfg.clientSecretFile != null) {
          FT_ALIVE_CLIENT_SECRET_FILE = "%d/client_secret";
        };

      serviceConfig = {
        ExecStart = lib.escapeShellArgs (
          [
            (lib.getExe cfg.package)
            "serve"
            "--listen"
            cfg.listen
            "--interval"
            cfg.interval
            "--min-active"
            (toString cfg.minActive)
            "--active-start"
            (toString cfg.activeStart)
            "--active-end"
            (toString cfg.activeEnd)
            "--rate"
            (toString cfg.rate)
          ]
          ++ lib.optionals (cfg.credentialsStore != null) ["--credentials-store" cfg.credentialsStore]
          ++ lib.optionals (cfg.clientId != "") ["--client-id" cfg.clientId]
          ++ lib.optionals (cfg.campuses != []) ["--campuses" (lib.concatMapStringsSep "," toString cfg.campuses)]
          ++ cfg.extraArgs
        );

        LoadCredential =
          lib.optional (cfg.adminTokenFile != null) "admin_token:${cfg.adminTokenFile}"
          ++ lib.optional (cfg.clientSecretFile != null) "client_secret:${cfg.clientSecretFile}";

        DynamicUser = true;
        StateDirectory = "ft_alive";
        StateDirectoryMode = "0700";
        UMask = "0077";

        Restart = "on-failure";
        RestartSec = 5;

        # Hardening: ft_alive only makes outbound HTTPS and serves one socket.
        CapabilityBoundingSet = "";
        AmbientCapabilities = "";
        NoNewPrivileges = true;
        LockPersonality = true;
        MemoryDenyWriteExecute = true;
        PrivateDevices = true;
        PrivateTmp = true;
        ProtectClock = true;
        ProtectControlGroups = true;
        ProtectHome = true;
        ProtectHostname = true;
        ProtectKernelLogs = true;
        ProtectKernelModules = true;
        ProtectKernelTunables = true;
        ProtectProc = "invisible";
        ProtectSystem = "strict";
        RestrictAddressFamilies = ["AF_UNIX" "AF_INET" "AF_INET6"];
        RestrictNamespaces = true;
        RestrictRealtime = true;
        RestrictSUIDSGID = true;
        SystemCallArchitectures = "native";
        SystemCallFilter = ["@system-service" "~@privileged @resources"];
      };
    };
  };
}
