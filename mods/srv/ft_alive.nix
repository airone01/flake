# feature: ft_alive - 42 uptime helper
# login sessions through the 42 API), feeding uppies per-campus. It runs on
# loopback next to uppies, which scrapes http://127.0.0.1:9142/metrics; see
# pkgs/ft_alive/docs/uppies.md for wiring the monitors.
#
# The 42 application secret rotates often and is deliberately NOT in sops: the
# service boots without it and takes it at runtime, persisting it across restarts
# in its StateDirectory. Only the admin token (stable) lives in sops.
#
# Setup:
#   1. Create a 42 OAuth app (client-credentials flow) and note its UID. Set it
#      as clientId below, or push it with the secret in step 3.
#   2. `sops secrets/ft_alive.yaml` with:
#        ft_alive:
#          admin_token: <a long random token, e.g. openssl rand -hex 32>
#   3. Deploy, then push the current 42 secret over an SSH tunnel:
#        ssh -L 9142:127.0.0.1:9142 air1.one
#        curl -X POST -H "Authorization: Bearer <admin_token>" \
#          -H 'Content-Type: application/json' \
#          --data '{"client_id":"<uid>","client_secret":"<secret>"}' \
#          http://127.0.0.1:9142/admin/credentials
#      Repeat step 3 whenever the secret rotates. Check it took with:
#        curl http://127.0.0.1:9142/readyz   # 200 once credentialed
#
# The service itself is pkgs/ft_alive/module.nix.
{config, ...}: {
  imports = [../../pkgs/ft_alive/module.nix];

  services.ft_alive = {
    enable = true;
    clientId = "u-s4t2ud-db1b6fe2923769e9aaf157f5307b1376d893d2a36ead7a4ce933313a5debd7e2";
    adminTokenFile = config.sops.secrets."ft_alive/admin_token".path;
  };

  sops.secrets."ft_alive/admin_token".sopsFile = ../../secrets/ft_alive.yaml;
}
