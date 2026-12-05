# feature: LSTR CI website. People sign in with GitHub and add their
# repositories by installing the LSTR GitHub App on them; once an admin
# approves a repository, its pushes and PRs are built and reported as commit
# statuses. Exposed through Hercules' traefik over WireGuard.
#
# Setup, in the GitHub App's settings (github.com/settings/apps/<slug>):
#   1. Webhook URL https://lstr.air1.one/webhook, with a secret
#      (`openssl rand -hex 32`).
#   2. Callback URL https://lstr.air1.one/auth/github/callback (sign-in).
#   3. Permissions: Commit statuses read & write, Contents read-only,
#      Pull requests read-only (Metadata comes with them). Events: Push,
#      Pull request. Installable by any account if others may add repos.
#   4. Generate a private key and a client secret.
#   5. `sops secrets/lstr.yaml` with:
#        lstr:
#          webhook_secret: <the webhook secret>
#          github_app_key: |
#            -----BEGIN RSA PRIVATE KEY-----
#            ...
#          github_client_secret: <the client secret>
#   6. Set `githubApp` below, then require the `LSTR` status on main.
{
  config,
  lib,
  pkgs,
  ...
}: let
  port = 8433;
  publicUrl = "https://lstr.air1.one";
  # The GitHub App (none of this is secret). null: statuses are only logged,
  # and nobody can add repositories.
  # { id = 123456; slug = "lstr-ci"; };
  githubApp = {
    id = 2748973;
    slug = "lstr-s2301";
  };
  # Client ID of the app, for sign-in. null disables sign-in.
  githubClientId = "Iv23lioyiBYHt84vuVfl";
  signIn = githubClientId != null;
  # GitHub logins that approve repositories; their own need no approval
  admins = ["airone01"];
in {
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
      LoadCredential =
        [
          "webhook_secret:${config.sops.secrets."lstr/webhook_secret".path}"
        ]
        ++ lib.optional (githubApp != null)
        "github_app_key:${config.sops.secrets."lstr/github_app_key".path}"
        ++ lib.optional signIn
        "github_client_secret:${config.sops.secrets."lstr/github_client_secret".path}";
      ExecStart = toString ([
          "${pkgs.lstr}/bin/lstr serve"
          # only reachable on wg0, see the firewall below
          "--listen 0.0.0.0:${toString port}"
          "--state-dir /var/lib/lstr"
          "--webhook-secret-file %d/webhook_secret"
          "--public-url ${publicUrl}"
        ]
        ++ map (a: "--admin ${a}") admins
        ++ lib.optionals (githubApp != null) [
          "--github-app-id ${toString githubApp.id}"
          "--github-app-slug ${githubApp.slug}"
          "--github-app-key-file %d/github_app_key"
        ]
        ++ lib.optionals signIn [
          "--github-client-id ${githubClientId}"
          "--github-client-secret-file %d/github_client_secret"
        ]);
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

  # Hercules reaches it through the tunnel only
  networking.firewall.interfaces.wg0.allowedTCPPorts = [port];

  sops.secrets =
    {
      "lstr/webhook_secret".sopsFile = ../../secrets/lstr.yaml;
    }
    // lib.optionalAttrs (githubApp != null) {
      "lstr/github_app_key".sopsFile = ../../secrets/lstr.yaml;
    }
    // lib.optionalAttrs signIn {
      "lstr/github_client_secret".sopsFile = ../../secrets/lstr.yaml;
    };
}
