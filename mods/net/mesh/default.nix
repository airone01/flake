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
# - Services open to the mesh only (`mesh.allowedTCPPorts`) trust a source
#   address, not an interface: they accept packets from the mesh's ranges,
#   arriving on any mesh link. A link may later carry DN42 traffic between
#   routers, and with several exits to DN42 a reply can come back over
#   another link than the one it left by, so neither the link nor connection
#   tracking can tell who sent a packet. The source can, because:
# - Routers filter what they forward (see forwardRules): a link to a host
#   may only send from that host's addresses, a link to another router from
#   the mesh's ranges (it passes on other hosts' traffic), and nothing from
#   outside (the internet, later DN42) may use the mesh's addresses or get
#   into the mesh.
#
# Later, DN42: peers get their own interfaces (wg-dn42-<name>) and a BGP
# protocol in the same bird, filtered separately. Keep them out of the mesh
# interfaces.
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

  addrs4 = mesh.addressesOf me "ipv4";
  addrs6 = mesh.addressesOf me "ipv6";
  # every address with its prefix length, as put on lo
  onLo = map (a: "${a}/32") addrs4 ++ map (a: "${a}/128") addrs6;

  # bird prefix set: [ a/32, b/32 ]
  set = len: xs: "[ ${lib.concatMapStringsSep ", " (x: "${x}${len}") xs} ]";

  # Only host routes inside the mesh ranges, so a peer cannot announce
  # anything else (a default route, someone's LAN, ...).
  meshRoutes4 = set "{32,32}" mesh.prefixes.ipv4;
  meshRoutes6 = set "{128,128}" mesh.prefixes.ipv6;

  exportCond =
    if node.router
    then "source ~ [ RTS_DEVICE, RTS_BABEL ]"
    else "source = RTS_DEVICE";

  # "tunnel" is wired with an RTT-based cost added: fast paths are preferred.
  babelInterfaces = lib.concatMapStringsSep "\n" (l: "  interface \"${l.ifname}\" { type tunnel; rxcost ${toString l.cost}; };") links;

  # Forward filter of routers, in the NixOS firewall's forward-allow chain:
  # established and related traffic is already accepted before it, all
  # ICMPv6 too (RFC 4890), and whatever it does not accept is dropped.
  quote = xs: "{ ${lib.concatMapStringsSep ", " (x: "\"${x}\"") xs} }";
  list = xs: "{ ${lib.concatStringsSep ", " xs} }";
  meshIfs = quote ifnames;
  dn42Ifs = "\"wg-dn42-*\"";
  forwardRules = lib.concatStrings [
    # WireGuard allows any source on a link (Babel needs that), so check here
    # that a host only sends as itself: no host can pass for another.
    # Logged: a host sending as another one is compromised or misconfigured.
    # A link to another router carries every host's traffic when a direct
    # path is down, so it may send from anywhere in the mesh.
    (lib.concatMapStrings (l: let
        viaRouter = registry.nodes.${l.peer}.router;
        from = family:
          if viaRouter
          then mesh.prefixes.${family}
          else mesh.addressesOf l.peer family;
        who =
          if viaRouter
          then "mesh addresses only, from ${l.peer}"
          else "only ${l.peer}'s addresses";
        not4 = "iifname \"${l.ifname}\" ip saddr != ${list (from "ipv4")}";
        not6 = "iifname \"${l.ifname}\" ip6 saddr != ${list (from "ipv6")}";
        logIt = "limit rate 10/minute burst 5 packets log prefix \"mesh: spoofed source: \" level warn";
      in ''
        ${not4} ${logIt}
        ${not4} drop comment "${who}"
        ${not6} ${logIt}
        ${not6} drop comment "${who}"
      '')
      links)
    (lib.optionalString (ifnames != []) ''
      iifname ${meshIfs} oifname ${meshIfs} accept comment "mesh to mesh"
      iifname ${meshIfs} oifname ${dn42Ifs} accept comment "mesh out to DN42"
    '')
    ''
      iifname ${dn42Ifs} ip saddr ${list mesh.prefixes.ipv4} drop comment "DN42 using our addresses"
      iifname ${dn42Ifs} ip6 saddr ${list mesh.prefixes.ipv6} drop comment "DN42 using our addresses"
      limit rate 10/minute burst 5 packets log prefix "mesh: refused forward: " level info
    ''
  ];

  # mesh.allowedTCPPorts: from the mesh's ranges, over a mesh link
  servicePorts = config.mesh.allowedTCPPorts;
  serviceRulesNft = lib.optionalString (servicePorts != [] && ifnames != []) (let
    ports = list (map toString servicePorts);
  in ''
    iifname ${meshIfs} ip saddr ${list mesh.prefixes.ipv4} tcp dport ${ports} accept comment "mesh services"
    iifname ${meshIfs} ip6 saddr ${list mesh.prefixes.ipv6} tcp dport ${ports} accept comment "mesh services"
  '');
  serviceRulesIptables = lib.concatStrings (lib.flatten (map (i:
    map (port: [
      (map (p: "iptables -A nixos-fw -i ${i} -s ${p} -p tcp --dport ${toString port} -j nixos-fw-accept\n") mesh.prefixes.ipv4)
      (map (p: "ip6tables -A nixos-fw -i ${i} -s ${p} -p tcp --dport ${toString port} -j nixos-fw-accept\n") mesh.prefixes.ipv6)
    ])
    servicePorts)
  ifnames));

  birdConfig = ''
    router id ${node.ipv4};

    protocol device {}

    # This host's stable addresses, as configured on lo.
    protocol direct own {
      ipv4 { import where net ~ ${set "/32" addrs4}; };
      ipv6 { import where net ~ ${set "/128" addrs6}; };
      interface "lo";
    }

    protocol babel mesh {
      # A restarted Babel starts its seqnos over, and the other hosts can
      # reject its routes until they climb past what they remember. A new
      # router id on each start makes it a new source, accepted right away.
      # Restarts happen on every change of an import filter (the ranges).
      randomize router id yes;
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
    # Always the main address, never the secondary one.
    # scan time: bird 3.4 can lose a route update when Babel withdraws a route
    # and installs another one milliseconds later (a neighbor restarting
    # Babel). The kernel keeps an "unreachable" route until the next scan
    # puts it right: 60 s by default, 5 s here.
    protocol kernel {
      scan time 5;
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
      scan time 5;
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
  options.mesh.allowedTCPPorts = lib.mkOption {
    type = lib.types.listOf lib.types.port;
    default = [];
    description = "TCP ports open to the mesh's hosts only, over its links.";
  };

  config = {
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
        # filterForward needs the nftables firewall
        filterForward = node.router;
        extraForwardRules = lib.mkIf node.router forwardRules;
        extraInputRules = lib.mkIf config.networking.nftables.enable serviceRulesNft;
        extraCommands = lib.mkIf (!config.networking.nftables.enable) serviceRulesIptables;
      };
      nftables.enable = lib.mkIf node.router true;

      # Every host by name, see `domain` in ./registry.nix
      hosts = mesh.hostEntries;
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
      # The stable addresses. Not networking.interfaces.lo: its unit is only
      # pulled in by network.target, which a switch never re-starts
      # (RefuseManualStart), so a new address would wait for a reboot.
      # A change reloads it rather than restarting it: a restart would drop the
      # addresses for a moment, and with them the routes and the SSH session
      # of a deploy running over the mesh. The addresses it added are kept in
      # a file, so the reload removes only those no longer configured.
      mesh-address = let
        state = "/run/mesh-address";
        apply = ''
          want="${lib.concatStringsSep " " onLo}"
          if [ -f ${state} ]; then
            for a in $(cat ${state}); do
              case " $want " in
                *" $a "*) ;;
                *) ip address del "$a" dev lo || true ;;
              esac
            done
          fi
          for a in $want; do
            ip address replace "$a" dev lo
          done
          echo "$want" > ${state}
        '';
      in {
        description = "Stable mesh addresses on lo";
        wantedBy = ["multi-user.target"];
        before = ["bird.service"];
        path = [pkgs.iproute2];
        serviceConfig = {
          Type = "oneshot";
          RemainAfterExit = true;
        };
        reloadIfChanged = true;
        script = apply;
        reload = apply;
        preStop = ''
          if [ -f ${state} ]; then
            for a in $(cat ${state}); do
              ip address del "$a" dev lo || true
            done
            rm ${state}
          fi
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
  };
}
