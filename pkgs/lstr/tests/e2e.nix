# LSTR's end-to-end test: the real NixOS service against a fake GitHub
# (fake_github.py), with small fixture flakes that build offline.
#   nix build .#checks.x86_64-linux.lstr-e2e
#   nix run .#checks.x86_64-linux.lstr-e2e.driverInteractive   # to debug
{
  pkgs,
  lstr,
}: let
  inherit (pkgs.stdenv.hostPlatform) system;
  secret = "e2e-webhook-secret-value";

  # Test-only key, generated at build time
  appKey = pkgs.runCommand "lstr-e2e-app-key" {nativeBuildInputs = [pkgs.openssl];} ''
    openssl genrsa -traditional -out $out 2048
  '';
  webhookSecret = pkgs.writeText "lstr-e2e-webhook-secret" secret;
  client = {
    id = "e2e-client";
    secret = "e2e-client-secret";
  };

  fixtures = pkgs.writeText "lstr-e2e-fixtures.json" (builtins.toJSON {
    app_id = 42;
    inherit client;
    users = [
      {
        id = 1;
        login = "boss";
        name = "The Admin";
        avatar_url = "https://avatars.githubusercontent.com/u/1";
      }
      {
        id = 5;
        login = "me";
        name = null;
        avatar_url = "https://avatars.githubusercontent.com/u/5";
      }
    ];
    installations = [
      {
        id = 10;
        account = {
          id = 5;
          login = "me";
          type = "User";
        };
        repositories = [
          {
            id = 1;
            full_name = "me/flake";
            private = false;
          }
        ];
      }
    ];
  });

  fakeGitHub =
    pkgs.writers.writePython3Bin "fake-github" {
      libraries = with pkgs.python3Packages; [pyjwt cryptography];
      flakeIgnore = ["E501"];
    }
    (builtins.readFile ./fake_github.py);
in
  pkgs.testers.runNixOSTest {
    name = "lstr-e2e";

    nodes.machine = {lib, ...}: {
      imports = [../module.nix];

      virtualisation = {
        memorySize = 2048;
        diskSize = 2048;
      };
      nix.settings = {
        experimental-features = ["nix-command" "flakes"];
        # offline: never fetch the global registry
        flake-registry = "";
      };
      environment.systemPackages = [pkgs.curl pkgs.git];

      systemd.services.fake-github = {
        wantedBy = ["multi-user.target"];
        serviceConfig.ExecStart = lib.escapeShellArgs [
          "${fakeGitHub}/bin/fake-github"
          "--fixtures"
          fixtures
          "--app-key"
          appKey
          "--webhook-secret"
          webhookSecret
          "--git-root"
          "/srv/git"
          "--git"
          "${pkgs.git}/bin/git"
        ];
      };

      services.lstr = {
        enable = true;
        package = lstr;
        listen = "127.0.0.1:8433";
        publicUrl = "http://127.0.0.1:8433";
        admins = ["boss"];
        webhookSecretFile = "${webhookSecret}";
        githubApp = {
          id = 42;
          slug = "lstr-e2e";
          keyFile = "${appKey}";
        };
        signIn = {
          clientId = client.id;
          clientSecretFile = "${pkgs.writeText "lstr-e2e-client-secret" client.secret}";
        };
        githubUrl = "http://127.0.0.1:9000";
        githubApiUrl = "http://127.0.0.1:9000";
      };
      # Started by the test once the fake GitHub listens, so the startup
      # sync finds it
      systemd.services.lstr.wantedBy = lib.mkForce [];
    };

    testScript =
      ''
        SYSTEM = "${system}"
        SECRET = "${secret}"
      ''
      + builtins.readFile ./e2e.py;
  }
