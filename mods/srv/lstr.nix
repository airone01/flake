# feature: LSTR CI website, builds PRs and pushes to main on GitHub webhooks,
# reports commit statuses, and lets people sign in with GitHub. Exposed through
# Hercules' traefik over WireGuard.
#
# Setup:
#   1. `sops secrets/lstr.yaml` with:
#        lstr:
#          webhook_secret: <random, e.g. `openssl rand -hex 32`>
#          github_token: <fine-grained PAT, "Commit statuses: write" on the repo>
#   2. GitHub repo → Settings → Webhooks: https://lstr.air1.one/webhook,
#      content type application/json, the secret above, events "Pushes" and
#      "Pull requests".
#   3. Require the `LSTR` status on main.
#   4. Sign-in (optional): GitHub → Settings → Developer settings → OAuth Apps
#      → New OAuth App, with homepage https://lstr.air1.one and callback URL
#      https://lstr.air1.one/auth/github/callback. Put its client secret in
#      secrets/lstr.yaml as `github_client_secret`, and its client ID below.
{
  config,
  lib,
  pkgs,
  ...
}: let
  port = 8433;
  repo = "airone01/flake";
  publicUrl = "https://lstr.air1.one";
  # Client ID of the GitHub OAuth app (not a secret). null disables sign-in.
  githubClientId = "Iv23lioyiBYHt84vuVfl";
  signIn = githubClientId != null;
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
          "github_token:${config.sops.secrets."lstr/github_token".path}"
        ]
        ++ lib.optional signIn
        "github_client_secret:${config.sops.secrets."lstr/github_client_secret".path}";
      ExecStart = toString ([
          "${pkgs.lstr}/bin/lstr serve"
          "--repo ${repo}"
          # only reachable on wg0, see the firewall below
          "--listen 0.0.0.0:${toString port}"
          "--state-dir /var/lib/lstr"
          "--webhook-secret-file %d/webhook_secret"
          "--token-file %d/github_token"
          "--public-url ${publicUrl}"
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
      "lstr/github_token".sopsFile = ../../secrets/lstr.yaml;
    }
    // lib.optionalAttrs signIn {
      "lstr/github_client_secret".sopsFile = ../../secrets/lstr.yaml;
    };
}
