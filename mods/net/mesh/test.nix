# VM test of the mesh module: a hub and two leaves that also have a direct
# link. Checks routing over the stable addresses, the hub forwarding, the
# direct path being preferred, the fallback through the hub when it dies, and
# renumbering (secondary addresses come and go without a restart), and the
# hub's forward filter, against a fake DN42 peer attached to it.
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
    dn42 = {
      private = "cLpBO9Q+QsZPfTgJUJpQ1XtfsQUD1PEmRBQWUH1wdHw=";
      public = "H4dRrcIAFApVxeZVHpRIa4FZzxgY8QgWBqDudFN/O0s=";
    };
  };

  # A web server on a leaf, open on its mesh link only (like Cetus' services)
  webPort = 8000;
  web = {
    systemd.services.web = {
      wantedBy = ["multi-user.target"];
      serviceConfig.ExecStart = "${pkgs.python3}/bin/python3 -m http.server ${toString webPort} --bind :: --directory /etc";
    };
  };

  mkNode = name: id: extra:
    {
      inherit id;
      router = false;
      ipv4 = "10.42.0.${toString id}";
      ipv6 = "fd42::${toString id}";
      secondary = {
        ipv4 = "10.43.0.${toString id}";
        ipv6 = "fd43::${toString id}";
      };
      publicKey = keys.${name}.public;
      privateKeyFile = "/etc/wg-mesh.key";
    }
    // extra;

  registry = {
    domain = "mesh.test";
    prefixes = {
      ipv4 = ["10.42.0.0/24" "10.43.0.0/24"];
      ipv6 = ["fd42::/48" "fd43::/48"];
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

  # leafb starts without its secondary address, and gets it on a switch
  withoutSecondary =
    registry
    // {
      nodes = registry.nodes // {leafb = removeAttrs registry.nodes.leafb ["secondary"];};
    };

  meshWith = reg: name: {
    imports = [(import ./. {registry = reg;})];
    # Full names only: the bare ones stay the test network's, which the
    # WireGuard endpoints dial.
    networking.hosts = pkgs.lib.mkForce (pkgs.lib.mapAttrs (_: pkgs.lib.take 1)
      (import ./lib.nix {
        inherit (pkgs) lib;
        registry = reg;
      }).hostEntries);
    environment.etc."wg-mesh.key" = {
      text = keys.${name}.private;
      mode = "0400";
    };
  };

  machine = name: {
    imports = [sopsModule (meshWith registry name)];
    environment.systemPackages = [pkgs.wireguard-tools pkgs.curl];
  };
in
  pkgs.testers.runNixOSTest {
    name = "mesh";
    nodes = {
      hub = {
        imports = [(machine "hub")];
        # the DN42 side, by hand: a link to the fake peer, routed statically
        networking.wireguard.interfaces.wg-dn42-test = {
          ips = ["fe80::1/64"];
          privateKeyFile = "/etc/wg-mesh.key";
          listenPort = 51010;
          peers = [
            {
              publicKey = keys.dn42.public;
              allowedIPs = ["172.23.0.1/32" "fd99::1/128"];
            }
          ];
        };
        networking.firewall.allowedUDPPorts = [51010];
      };
      leafa = {
        imports = [(machine "leafa") web];
        mesh.allowedTCPPorts = [webPort];
      };
      # Someone on DN42, with an address outside the mesh
      dn42 = {
        imports = [web];
        environment.systemPackages = [pkgs.curl pkgs.tcpdump];
        networking.firewall.allowedTCPPorts = [webPort];
        environment.etc."wg-dn42.key" = {
          text = keys.dn42.private;
          mode = "0400";
        };
        networking.wireguard.interfaces.wg-hub = {
          ips = ["172.23.0.1/32" "fd99::1/128"];
          privateKeyFile = "/etc/wg-dn42.key";
          peers = [
            {
              publicKey = keys.hub.public;
              endpoint = "hub:51010";
              persistentKeepalive = 5;
              allowedIPs = ["10.42.0.0/24" "10.43.0.0/24" "fd42::/48" "fd43::/48"];
            }
          ];
        };
      };
      # Boots without the mesh and switches to it, like a real deploy does:
      # units only pulled in at boot would be missed.
      leafb = {
        imports = [sopsModule];
        environment.systemPackages = [pkgs.wireguard-tools pkgs.curl];
        specialisation = {
          mesh.configuration = meshWith withoutSecondary "leafb";
          renumbered.configuration = meshWith registry "leafb";
        };
      };
    };

    testScript = ''
      def switch(spec):
          leafb.succeed(f"/run/booted-system/specialisation/{spec}/bin/switch-to-configuration test")

      start_all()
      leafb.wait_for_unit("multi-user.target")
      switch("mesh")
      for m in (hub, leafa, leafb):
          m.wait_for_unit("bird.service")
          m.wait_for_unit("network-online.target")

      with subtest("every host reaches every other one, over IPv4 and IPv6"):
          for m in (hub, leafa, leafb):
              for addr in ("10.42.0.1", "10.42.0.2", "10.42.0.3", "fd42::1", "fd42::2", "fd42::3"):
                  m.wait_until_succeeds(f"ping -c1 -W1 {addr}", timeout=60)

      with subtest("hosts are reachable by name"):
          leafb.succeed("getent ahostsv4 leafa.mesh.test | grep -q '^10.42.0.2 '")
          leafb.succeed("ping -c1 -W1 hub.mesh.test")
          leafb.succeed("ping -6 -c1 -W1 leafa.mesh.test")

      with subtest("secondary addresses are reachable too"):
          for m in (hub, leafa, leafb):
              for addr in ("10.43.0.1", "10.43.0.2", "fd43::1", "fd43::2"):
                  m.wait_until_succeeds(f"ping -c1 -W1 {addr}", timeout=60)

      with subtest("leaves do not offer transit"):
          # leafb's route to the hub must be its own link, never via leafa
          leafb.succeed("ip route get 10.42.0.1 | grep -q 'dev wg-hub'")
          hub.succeed("birdc show route for 10.42.0.3 all | grep -q 'on wg-leafb'")
          hub.fail("birdc show route for 10.42.0.3 all | grep -q 'on wg-leafa'")

      with subtest("replies use the stable address"):
          leafb.succeed("ip route get 10.42.0.1 | grep -q 'src 10.42.0.3'")
          # the main one, also towards a secondary address
          leafa.succeed("ip route get 10.43.0.1 | grep -q 'src 10.42.0.2'")
          leafa.succeed("ip route get fd43::1 | grep -q 'src fd42::2'")

      with subtest("the direct link is preferred over the hub"):
          leafb.wait_until_succeeds("ip route get 10.42.0.2 | grep -q 'dev wg-leafa'", timeout=60)

      leafa.wait_for_unit("web.service")
      web = "curl -sf --max-time 5 -o /dev/null"

      with subtest("mesh services trust the mesh's addresses, over any link"):
          # leafb to leafa over their direct link, not the hub
          leafb.succeed(f"{web} http://10.42.0.2:${toString webPort}/")
          leafb.succeed(f"{web} 'http://[fd42::2]:${toString webPort}/'")

      with subtest("a mesh link does not vouch for an address outside the mesh"):
          # What DN42 traffic crossing the mesh will look like: an address
          # outside the mesh, that leafa routes through the hub. Trusting the
          # link would let it in.
          hub.succeed("ip address add 192.0.2.1/32 dev lo; ip address add 2001:db8:42::1/128 dev lo")
          leafa.succeed("ip route add 192.0.2.1/32 via inet6 fe80::1 dev wg-hub")
          leafa.succeed("ip -6 route add 2001:db8:42::1/128 via fe80::1 dev wg-hub")
          hub.fail(f"{web} --interface 192.0.2.1 http://10.42.0.2:${toString webPort}/")
          hub.fail(f"{web} --interface 2001:db8:42::1 'http://[fd42::2]:${toString webPort}/'")
          # the same link, from the hub's mesh address
          hub.succeed(f"{web} http://10.42.0.2:${toString webPort}/")
          hub.succeed(f"{web} 'http://[fd42::2]:${toString webPort}/'")
          hub.succeed("ip address del 192.0.2.1/32 dev lo; ip address del 2001:db8:42::1/128 dev lo")
          leafa.succeed("ip route del 192.0.2.1/32; ip -6 route del 2001:db8:42::1/128")

      with subtest("losing the direct link falls back to the hub"):
          leafa.succeed("systemctl stop wireguard-wg-leafb.service")
          leafb.wait_until_succeeds("ip route get 10.42.0.2 | grep -q 'dev wg-hub'", timeout=90)
          leafb.succeed("ping -c3 -W2 10.42.0.2")
          leafb.succeed("ping -c3 -W2 fd42::2")

      with subtest("and it comes back"):
          leafa.succeed("systemctl start wireguard-wg-leafb.service")
          leafb.wait_until_succeeds("ip route get 10.42.0.2 | grep -q 'dev wg-leafa'", timeout=90)

      with subtest("a restarted Babel is accepted again right away"):
          # measured 9 to 60 s without the kernel protocol's short scan time
          for _ in range(4):
              leafa.succeed("birdc restart mesh")
              hub.wait_until_succeeds("ping -c1 -W1 10.42.0.2", timeout=25)
              leafb.wait_until_succeeds("ping -c1 -W1 10.42.0.2", timeout=25)

      # The leaves learn no DN42 routes yet (no BGP), so point them at the hub.
      for m, src4, src6 in ((leafa, "10.42.0.2", "fd42::2"), (leafb, "10.42.0.3", "fd42::3")):
          m.succeed(f"ip route replace 172.23.0.1/32 via inet6 fe80::1 dev wg-hub src {src4}")
          m.succeed(f"ip -6 route replace fd99::1/128 via fe80::1 dev wg-hub src {src6}")
      dn42.wait_for_unit("web.service")
      get = "curl -sf --max-time 5 -o /dev/null"

      with subtest("the mesh can reach DN42, and the replies come back"):
          leafa.wait_until_succeeds(f"{get} http://172.23.0.1:${toString webPort}/", timeout=60)
          leafa.succeed(f"{get} 'http://[fd99::1]:${toString webPort}/'")

      with subtest("DN42 cannot reach into the mesh"):
          dn42.succeed("ping -c1 -W2 hub")  # the peer itself works
          dn42.fail(f"{get} http://10.42.0.2:${toString webPort}/")
          dn42.fail(f"{get} 'http://[fd42::2]:${toString webPort}/'")
          hub.wait_until_succeeds("journalctl -k | grep -q 'mesh: refused forward: .*SRC=172.23.0.1'", timeout=10)

      with subtest("a mesh host cannot pass for another one"):
          # leafb sends as leafa, then as itself, while the DN42 peer listens:
          # nothing may arrive from leafa's addresses. (The hub's kernel
          # already drops the IPv4 one, by reverse path; the forward filter
          # drops and logs the IPv6 one.)
          dn42.succeed("(timeout 25 tcpdump -nli wg-hub -w /tmp/web.pcap 'tcp port ${toString webPort}' >/dev/null 2>&1 &)")
          dn42.wait_until_succeeds("pgrep -x tcpdump")
          leafb.succeed("ip address add 10.42.0.2/32 dev lo; ip address add fd42::2/128 dev lo")
          leafb.fail(f"{get} --interface 10.42.0.2 http://172.23.0.1:${toString webPort}/")
          leafb.fail(f"{get} --interface fd42::2 'http://[fd99::1]:${toString webPort}/'")
          leafb.succeed("ip address del 10.42.0.2/32 dev lo; ip address del fd42::2/128 dev lo")
          leafb.succeed(f"{get} --interface 10.42.0.3 http://172.23.0.1:${toString webPort}/")
          leafb.succeed(f"{get} --interface fd42::3 'http://[fd99::1]:${toString webPort}/'")
          dn42.wait_until_fails("pgrep -x tcpdump", timeout=30)
          count = lambda f: int(dn42.succeed(f"tcpdump -nr /tmp/web.pcap '{f}' 2>/dev/null | wc -l").strip())
          assert count("src 10.42.0.3") > 0 and count("src fd42::3") > 0, "the capture saw nothing"
          assert count("src 10.42.0.2 or src fd42::2") == 0, "a spoofed packet got through"
          hub.succeed("journalctl -k | grep 'mesh: spoofed source: ' | grep 'IN=wg-leafb' | grep -q 'SRC=fd42:0000:0000:0000:0000:0000:0000:0002 '")

      started = lambda: leafb.succeed("systemctl show -P ActiveEnterTimestampMonotonic mesh-address.service")

      with subtest("adding a secondary address reloads, the main one stays"):
          before = started()
          switch("renumbered")
          assert started() == before, "mesh-address was restarted, not reloaded"
          leafb.succeed("ip -br address show lo | grep -q 10.42.0.3/32")
          for addr in ("10.43.0.3", "fd43::3"):
              hub.wait_until_succeeds(f"ping -c1 -W1 {addr}", timeout=60)
              leafa.wait_until_succeeds(f"ping -c1 -W1 {addr}", timeout=60)

      with subtest("removing it takes it off lo and out of the routes"):
          before = started()
          switch("mesh")
          assert started() == before, "mesh-address was restarted, not reloaded"
          leafb.succeed("ip -br address show lo | grep -q 10.42.0.3/32")
          leafb.fail("ip address show lo | grep -q -e 10.43.0.3 -e fd43::3")
          hub.wait_until_fails("birdc show route 10.43.0.3/32 | grep -q 10.43.0.3/32", timeout=90)
          hub.succeed("ping -c1 -W1 10.42.0.3")
    '';
  }
