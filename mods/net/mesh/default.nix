# feature: private WireGuard mesh between my hosts, routed with Babel (bird)
#
# Layout (the data lives in ./registry.nix):
# - One WireGuard interface per link (wg-<peer>), with exactly one peer that is
#   allowed every address. Each interface is just a pipe: WireGuard does no
#   routing, so several paths to the same host can exist side by side.
# - Each host has one stable address (/32 and /128) on `lo`. Services, SSH and
#   deploys use it, never a link address.
# - bird runs Babel over all links. It announces each host's stable address
#   and installs the best route to every other one, switching to another path
#   within seconds when a link dies. The links only carry a fe80::<id> address,
#   which Babel needs, and IPv4 routes use it as their next hop (RFC 9229).
# - Only hosts marked `router` pass on routes they learned and forward traffic
#   between their links (Hercules, the hub). The others announce themselves
#   only, so traffic between two hosts never goes through a laptop.
#
# Later, DN42: peers get their own interfaces and a BGP protocol in the same
# bird, filtered separately. Keep them out of the mesh interfaces, which
# `allowTCP` in ./lib.nix opens services on.
#
# The function argument exists for the VM test (./test.nix).
{registry ? import ./registry.nix}: {
  config,
  lib,
  pkgs,
  ...
}: let
  mesh = import ./lib.nix {inherit lib registry;};
  me = config.networking.hostName;
  node = registry.nodes.${me};
  links = mesh.linksOf me;
  ifnames = map (l: l.ifname) links;

  babelPort = 6696;

  useSops = node ? sopsFile;
  keyFile =
    if useSops
    then config.sops.secrets."wireguard/private_key".path
    else node.privateKeyFile;

  # Only host routes inside the mesh ranges, so a peer cannot announce
  # anything else (a default route, someone's LAN, ...).
  meshRoutes4 = "[ ${registry.prefixes.ipv4}{32,32} ]";
  meshRoutes6 = "[ ${registry.prefixes.ipv6}{128,128} ]";

  exportCond =
    if node.router
    then "source ~ [ RTS_DEVICE, RTS_BABEL ]"
    else "source = RTS_DEVICE";

  # "tunnel" is wired with an RTT-based cost added: fast paths are preferred.
  babelInterfaces = lib.concatMapStringsSep "\n" (l: "  interface \"${l.ifname}\" { type tunnel; rxcost ${toString l.cost}; };") links;

  birdConfig = ''
    router id ${node.ipv4};

    protocol device {}

    # This host's stable addresses, as configured on lo.
    protocol direct own {
      ipv4 { import where net ~ [ ${node.ipv4}/32 ]; };
      ipv6 { import where net ~ [ ${node.ipv6}/128 ]; };
      interface "lo";
    }

    protocol babel mesh {
    ${babelInterfaces}
      ipv4 {
        import where net ~ ${meshRoutes4};
        export where ${exportCond};
      };
      ipv6 {
        import where net ~ ${meshRoutes6};
        export where ${exportCond};
      };
    }

    # Install what Babel learned. The source address makes replies come back
    # to the stable address, not to whatever the kernel would pick (a LAN IP).
    protocol kernel {
      ipv4 {
        import none;
        export filter {
          if source != RTS_BABEL then reject;
          krt_prefsrc = ${node.ipv4};
          accept;
        };
      };
    }
    protocol kernel {
      ipv6 {
        import none;
        export filter {
          if source != RTS_BABEL then reject;
          krt_prefsrc = ${node.ipv6};
          accept;
        };
      };
    }
  '';
in {
  warnings =
    map (l: "mesh: link ${l.from} -> ${l.to} is skipped until both public keys are in mods/net/mesh/registry.nix")
    (mesh.pendingLinksOf me);

  networking = {
    wireguard.interfaces = lib.listToAttrs (map (l:
      lib.nameValuePair l.ifname {
        ips = ["fe80::${toString node.id}/64"];
        privateKeyFile = keyFile;
        inherit (l) listenPort mtu;
        # routes come from Babel, not from allowedIPs
        allowedIPsAsRoutes = false;
        peers = [
          {
            name = l.peer;
            inherit (registry.nodes.${l.peer}) publicKey;
            allowedIPs = ["0.0.0.0/0" "::/0"];
            inherit (l) endpoint;
            # keeps the NAT mapping open on the dialing side
            persistentKeepalive =
              if l.endpoint != null
              then 25
              else null;
          }
        ];
      })
    links);

    firewall = {
      allowedUDPPorts = lib.filter (p: p != null) (map (l: l.listenPort) links);
      interfaces = lib.genAttrs ifnames (_: {allowedUDPPorts = [babelPort];});
    };
  };

  boot.kernel.sysctl = lib.mkIf node.router {
    "net.ipv4.ip_forward" = 1;
    "net.ipv6.conf.all.forwarding" = 1;
  };

  services.bird = {
    enable = true;
    config = birdConfig;
  };

  sops.secrets = lib.mkIf useSops {
    "wireguard/private_key" = {
      owner = "root";
      mode = "0400";
      sopsFile = node.sopsFile or null;
    };
  };

  systemd.services = {
    # The stable address. Not networking.interfaces.lo: its unit is only
    # pulled in by network.target, which a switch never re-starts
    # (RefuseManualStart), so a new address would wait for a reboot.
    mesh-address = {
      description = "Stable mesh address on lo";
      wantedBy = ["multi-user.target"];
      before = ["bird.service"];
      path = [pkgs.iproute2];
      serviceConfig = {
        Type = "oneshot";
        RemainAfterExit = true;
      };
      script = ''
        ip -4 address replace ${node.ipv4}/32 dev lo
        ip -6 address replace ${node.ipv6}/128 dev lo
      '';
      # runs the old version on change, so a renumbered host drops its old one
      preStop = ''
        ip -4 address del ${node.ipv4}/32 dev lo || true
        ip -6 address del ${node.ipv6}/128 dev lo || true
      '';
    };

    # Hosts without sops: create the key on first boot, it never leaves the host.
    wireguard-mesh-key = lib.mkIf (!useSops) {
      description = "Generate the mesh WireGuard key";
      wantedBy = ["multi-user.target"];
      before = map (n: "wireguard-${n}.service") ifnames;
      requiredBy = map (n: "wireguard-${n}.service") ifnames;
      path = [pkgs.wireguard-tools];
      serviceConfig = {
        Type = "oneshot";
        RemainAfterExit = true;
      };
      script = ''
        if [ ! -s ${keyFile} ]; then
          umask 077
          mkdir -p "$(dirname ${keyFile})"
          wg genkey > ${keyFile}
        fi
        echo "mesh public key (put it in mods/net/mesh/registry.nix): $(wg pubkey < ${keyFile})"
      '';
    };
  };
}
