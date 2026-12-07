# feature: LSTR CI website. People sign in with GitHub and add their
# repositories by installing the LSTR GitHub App on them; once an admin
# approves a repository, its pushes and PRs are built and reported as commit
# statuses. Exposed through Hercules' traefik over the mesh (mods/net/mesh).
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
#
# The service itself is pkgs/lstr/module.nix.
{
  config,
  lib,
  ...
}: let
  mesh = import ../net/mesh/lib.nix {inherit lib;};
  port = 8433;
  secret = name: config.sops.secrets."lstr/${name}".path;
in {
  imports = [../../pkgs/lstr/module.nix];

  services.lstr = {
    enable = true;
    # only reachable from the mesh, see the firewall below
    listen = "0.0.0.0:${toString port}";
    publicUrl = "https://lstr.air1.one";
    # their own repositories need no approval
    admins = ["airone01"];
    webhookSecretFile = secret "webhook_secret";
    githubApp = {
      id = 2748973;
      slug = "lstr-s2301";
      keyFile = secret "github_app_key";
    };
    signIn = {
      clientId = "Iv23lioyiBYHt84vuVfl";
      clientSecretFile = secret "github_client_secret";
    };
  };

  # Hercules reaches it through the tunnel only
  networking.firewall.interfaces = mesh.allowTCP config.networking.hostName [port];

  sops.secrets = {
    "lstr/webhook_secret".sopsFile = ../../secrets/lstr.yaml;
    "lstr/github_app_key".sopsFile = ../../secrets/lstr.yaml;
    "lstr/github_client_secret".sopsFile = ../../secrets/lstr.yaml;
  };
}
