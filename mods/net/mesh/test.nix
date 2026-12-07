# VM test of the mesh module: a hub and two leaves that also have a direct
# link. Checks routing over the stable addresses, the hub forwarding, the
# direct path being preferred, and the fallback through the hub when it dies.
#   nix build .#checks.x86_64-linux.mesh
#   nix run .#checks.x86_64-linux.mesh.driverInteractive   # to debug
{
  pkgs,
  # the mesh module declares sops secrets on hosts that use it
  sopsModule,
}: let
  # Test-only keys, generated for this file.
  keys = {
    hub = {
      private = "iHoplxv4JilSiIKmFQG01/Yu7PnrXlOQFCEO9O4nFnc=";
      public = "yzWSrG5d6FNYBvrSN+23nvjzplFPG9UQ2PgtEiyxCT0=";
    };
    leafa = {
      private = "sNrgX3msP27jXLOgfYLbv6TMGEQFANjoNnPP9+3UKU8=";
      public = "N5vahOO3ZW7hhzsflzBVr4lQOadnPBNBKO3UWSiBMS8=";
    };
    leafb = {
      private = "IBcq0mDTifk0zxntARAa7SEesZZEsgmh+6tgJMIRb00=";
      public = "glsLH6sXxmmEBrRoR40kDaiZbLZMd6pVquY4PltYVHE=";
    };
  };

  mkNode = name: id: extra:
    {
      inherit id;
      router = false;
      ipv4 = "10.42.0.${toString id}";
      ipv6 = "fd42::${toString id}";
      publicKey = keys.${name}.public;
      privateKeyFile = "/etc/wg-mesh.key";
    }
    // extra;

  registry = {
    prefixes = {
      ipv4 = "10.42.0.0/24";
      ipv6 = "fd42::/48";
    };
    nodes = {
      hub = mkNode "hub" 1 {
        router = true;
        endpoint = "hub";
      };
      leafa = mkNode "leafa" 2 {endpoint = "leafa";};
      leafb = mkNode "leafb" 3 {};
    };
    links = [
      {
        from = "leafa";
        to = "hub";
        port = 51001;
      }
      {
        from = "leafb";
        to = "hub";
        port = 51002;
      }
      {
        from = "leafb";
        to = "leafa";
        port = 51003;
      }
    ];
  };

  mesh = name: {
    imports = [(import ./. {inherit registry;})];
    environment.etc."wg-mesh.key" = {
      text = keys.${name}.private;
      mode = "0400";
    };
  };

  machine = name: {
    imports = [sopsModule (mesh name)];
    environment.systemPackages = [pkgs.wireguard-tools];
  };
in
  pkgs.testers.runNixOSTest {
    name = "mesh";
    nodes = {
      hub = machine "hub";
      leafa = machine "leafa";
      # Boots without the mesh and switches to it, like a real deploy does:
      # units only pulled in at boot would be missed.
      leafb = {
        imports = [sopsModule];
        environment.systemPackages = [pkgs.wireguard-tools];
        specialisation.mesh.configuration = mesh "leafb";
      };
    };

    testScript = ''
      start_all()
      leafb.wait_for_unit("multi-user.target")
      leafb.succeed("/run/current-system/specialisation/mesh/bin/switch-to-configuration test")
      for m in (hub, leafa, leafb):
          m.wait_for_unit("bird.service")
          m.wait_for_unit("network-online.target")

      with subtest("every host reaches every other one, over IPv4 and IPv6"):
          for m in (hub, leafa, leafb):
              for addr in ("10.42.0.1", "10.42.0.2", "10.42.0.3", "fd42::1", "fd42::2", "fd42::3"):
                  m.wait_until_succeeds(f"ping -c1 -W1 {addr}", timeout=60)

      with subtest("leaves do not offer transit"):
          # leafb's route to the hub must be its own link, never via leafa
          leafb.succeed("ip route get 10.42.0.1 | grep -q 'dev wg-hub'")
          hub.succeed("birdc show route for 10.42.0.3 all | grep -q 'on wg-leafb'")
          hub.fail("birdc show route for 10.42.0.3 all | grep -q 'on wg-leafa'")

      with subtest("replies use the stable address"):
          leafb.succeed("ip route get 10.42.0.1 | grep -q 'src 10.42.0.3'")

      with subtest("the direct link is preferred over the hub"):
          leafb.wait_until_succeeds("ip route get 10.42.0.2 | grep -q 'dev wg-leafa'", timeout=60)

      with subtest("losing the direct link falls back to the hub"):
          leafa.succeed("systemctl stop wireguard-wg-leafb.service")
          leafb.wait_until_succeeds("ip route get 10.42.0.2 | grep -q 'dev wg-hub'", timeout=90)
          leafb.succeed("ping -c3 -W2 10.42.0.2")
          leafb.succeed("ping -c3 -W2 fd42::2")

      with subtest("and it comes back"):
          leafa.succeed("systemctl start wireguard-wg-leafb.service")
          leafb.wait_until_succeeds("ip route get 10.42.0.2 | grep -q 'dev wg-leafa'", timeout=90)
    '';
  }
