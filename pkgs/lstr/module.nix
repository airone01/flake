# The LSTR CI website as a NixOS service. Hosts set the options; see
# mods/srv/lstr.nix for cetus, and test.nix for the end-to-end test.
{
  config,
  lib,
  pkgs,
  ...
}: let
  cfg = config.services.lstr;
  inherit (lib) mkOption types;
in {
  options.services.lstr = {
    enable = lib.mkEnableOption "the LSTR CI website";

    package = mkOption {
      type = types.package;
      default = pkgs.lstr;
      defaultText = lib.literalExpression "pkgs.lstr";
    };

    listen = mkOption {
      type = types.str;
      default = "127.0.0.1:8433";
      description = "Address to listen on.";
    };

    publicUrl = mkOption {
      type = types.nullOr types.str;
      default = null;
      example = "https://lstr.example.org";
      description = "Public base URL, for log links and sign-in callbacks.";
    };

    jobs = mkOption {
      type = types.ints.positive;
      default = 1;
      description = "Jobs to run in parallel.";
    };

    admins = mkOption {
      type = types.listOf types.str;
      default = [];
      description = "GitHub logins that approve repositories; their own need no approval.";
    };

    skipBranches = mkOption {
      type = types.listOf types.str;
      default = [];
      example = ["release-please--branches--*"];
      description = ''
        Globs of branches to skip, matched against a repository's own branches
        only (never forks'). Useful for release-automation branches such as
        release-please's. `*` matches any run of characters, `?` one.
      '';
    };

    webhookSecretFile = mkOption {
      type = types.str;
      description = "File containing the GitHub App's webhook secret.";
    };

    githubApp = mkOption {
      default = null;
      description = "The GitHub App. Without it, statuses are only logged and nobody can add repositories.";
      type = types.nullOr (types.submodule {
        options = {
          id = mkOption {type = types.ints.positive;};
          slug = mkOption {
            type = types.str;
            description = "As in github.com/apps/<slug>.";
          };
          keyFile = mkOption {
            type = types.str;
            description = "File containing the app's private key (PEM).";
          };
        };
      });
    };

    signIn = mkOption {
      default = null;
      description = "Signing in with GitHub, through the app's OAuth client. Needs `publicUrl`.";
      type = types.nullOr (types.submodule {
        options = {
          clientId = mkOption {type = types.str;};
          clientSecretFile = mkOption {type = types.str;};
        };
      });
    };

    githubUrl = mkOption {
      type = types.str;
      default = "https://github.com";
      description = "GitHub's web URL. Tests point it at a fake.";
    };

    githubApiUrl = mkOption {
      type = types.str;
      default = "https://api.github.com";
      description = "GitHub's API URL. Tests point it at a fake.";
    };
  };

  config = lib.mkIf cfg.enable {
    systemd.services.lstr = {
      description = "LSTR CI website";
      wantedBy = ["multi-user.target"];
      wants = ["network-online.target"];
      after = ["network-online.target"];

      # nix builds through the daemon, git2 fetches over HTTPS
      path = [config.nix.package pkgs.git];
      environment.RUST_LOG = "info";

      serviceConfig = {
        User = "lstr";
        Group = "lstr";
        StateDirectory = "lstr";
        # temp checkouts, one per evaluated ref
        PrivateTmp = true;
        # Secrets are read from systemd's credentials, never from their source
        LoadCredential =
          ["webhook_secret:${cfg.webhookSecretFile}"]
          ++ lib.optional (cfg.githubApp != null) "github_app_key:${cfg.githubApp.keyFile}"
          ++ lib.optional (cfg.signIn != null) "github_client_secret:${cfg.signIn.clientSecretFile}";
        ExecStart = lib.escapeShellArgs (
          [
            "${cfg.package}/bin/lstr"
            "serve"
            "--listen"
            cfg.listen
            "--state-dir"
            "/var/lib/lstr"
            "--jobs"
            (toString cfg.jobs)
            "--webhook-secret-file"
            "%d/webhook_secret"
            "--github-url"
            cfg.githubUrl
            "--github-api-url"
            cfg.githubApiUrl
          ]
          ++ lib.optionals (cfg.publicUrl != null) ["--public-url" cfg.publicUrl]
          ++ lib.concatMap (a: ["--admin" a]) cfg.admins
          ++ lib.concatMap (b: ["--skip-branch" b]) cfg.skipBranches
          ++ lib.optionals (cfg.githubApp != null) [
            "--github-app-id"
            (toString cfg.githubApp.id)
            "--github-app-slug"
            cfg.githubApp.slug
            "--github-app-key-file"
            "%d/github_app_key"
          ]
          ++ lib.optionals (cfg.signIn != null) [
            "--github-client-id"
            cfg.signIn.clientId
            "--github-client-secret-file"
            "%d/github_client_secret"
          ]
        );
        Restart = "on-failure";

        ProtectSystem = "strict";
        ProtectHome = true;
        PrivateDevices = true;
        ProtectKernelTunables = true;
        ProtectKernelModules = true;
        ProtectControlGroups = true;
        NoNewPrivileges = true;
      };
    };

    users.users.lstr = {
      isSystemUser = true;
      group = "lstr";
      home = "/var/lib/lstr";
    };
    users.groups.lstr = {};
  };
}
