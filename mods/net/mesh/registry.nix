# The mesh: every host, every WireGuard link between them, and their addresses.
# This is the only file to touch to add a host, a link, or (later) a DN42 peer.
# See ./default.nix for how it becomes interfaces and routes.
{
  # Ranges the mesh's routing protocol accepts routes for (one, or a list).
  # Hosts get one stable /32 and /128 out of them, on `lo`, so they keep their
  # address whatever link the traffic takes.
  # Our DN42 allocation (AS4242421134), registered at git.dn42.dev.
  # To renumber, add the new range here and the new addresses as `secondary`,
  # deploy everywhere, swap main and secondary, deploy, then drop the old
  # range and addresses and deploy again. A change of ranges restarts Babel,
  # which cuts each host off for a few seconds.
  # Hosts are <name>.<domain> (and plain <name>) on every mesh host, through
  # /etc/hosts. The zone in DN42 later, served from the same data, so the
  # names stay the same
  # TODO: When registering on DN42 registry, need the routers as
  # nservers once a peer is up.
  domain = "r1.dn42";

  prefixes = {
    ipv4 = "172.22.93.32/27";
    ipv6 = "fd32:6588:2f58::/48";
  };

  # DN42, on the routers. They talk BGP to each other over the mesh (iBGP,
  # between their stable addresses) and announce `prefixes` to DN42.
  # ranges: DN42's address space. Routers announce exactly these into Babel,
  #   so the other hosts send DN42 traffic to the nearest router and BGP
  #   takes it on from there; on routers they are unreachable unless BGP
  #   knows better, so DN42 addresses never go out to the internet.
  dn42 = {
    asn = 4242421134;
    ranges = {
      ipv4 = ["172.20.0.0/14"];
      ipv6 = ["fd00::/8"];
    };
  };

  # ipv4, ipv6: main address. Router id, source of outgoing traffic, and
  #   what other hosts' configs point at (Traefik's backends).
  # secondary: optional { ipv4, ipv6; }, announced and reachable as well,
  #   never used as source. For renumbering.
  # id: small and unique, used for the per-link fe80::<id> address.
  # router: passes on routes and forwards traffic for other hosts. Other
  #   hosts only announce themselves, so traffic never goes through a laptop.
  # publicKey: null until the host's key exists; its links are skipped
  #   (with a warning) until then.
  # Private key, one per host and shared by all of its links:
  #   sopsFile: decrypted by sops-nix (needs the host's SSH host key), or
  #   privateKeyFile: generated on the host on first boot if missing.
  #   Read its public key with `wg pubkey < <file>` as root.
  # endpoint: public address that other hosts dial, for hosts that listen.
  nodes = {
    hercules = {
      id = 1;
      router = true;
      ipv4 = "172.22.93.33";
      ipv6 = "fd32:6588:2f58::1";
      endpoint = "air1.one";
      publicKey = "j9diCNMlehtrvDgCnQfMS0qI2Q/b7Wbo5HRBIUSMUV4=";
      sopsFile = ../../../secrets/wireguard-hercules.yaml;
    };
    cetus = {
      id = 2;
      router = false;
      ipv4 = "172.22.93.34";
      ipv6 = "fd32:6588:2f58::2";
      publicKey = "nVwD5clPmYIMsV/kNaQn8z8I7QJVb4M5aXLN+f3LjgI=";
      sopsFile = ../../../secrets/wireguard-cetus.yaml;
    };
    # The laptops have no SSH host key, so sops-nix cannot decrypt there.
    cassiopeia = {
      id = 3;
      router = false;
      ipv4 = "172.22.93.35";
      ipv6 = "fd32:6588:2f58::3";
      publicKey = "uCDMQ0o3pV1nAFKKYf9Kh++LHm/VLw1NI5yz7gn8/zI=";
      privateKeyFile = "/var/lib/wireguard/mesh.key";
    };
    lyra = {
      id = 4;
      router = false;
      ipv4 = "172.22.93.36";
      ipv6 = "fd32:6588:2f58::4";
      publicKey = "FvZCxX5J+LZEteHE3s9HMyxt39yProL5X/2Rsv9z128=";
      privateKeyFile = "/var/lib/wireguard/mesh.key";
    };
    # DN42 entry points, VPS behind a provider NAT: their public address is
    # not ours to choose, and each listening port is mapped to a random one.
    # TODO: publicKey once installed.
    caelum = {
      id = 5;
      router = true;
      ipv4 = "172.22.93.37";
      ipv6 = "fd32:6588:2f58::5";
      endpoint = "57.129.106.133";
      publicKey = "z17BqiHY3UPWNF1ktKimTXkwyzI0/vXnnYjdIu/RmTY=";
      privateKeyFile = "/var/lib/wireguard/mesh.key";
    };
    crux = {
      id = 6;
      router = true;
      ipv4 = "172.22.93.38";
      ipv6 = "fd32:6588:2f58::6";
      endpoint = "51.210.214.70";
      publicKey = "r6MOZFRhVoI68RMqVU2z5qk3Hzs3m5INXDV0AOjkXFg=";
      privateKeyFile = "/var/lib/wireguard/mesh.key";
    };
  };

  # Point-to-point links, one WireGuard interface each (named wg-<peer> on
  # both sides). `from` dials `to` at `to`'s endpoint:port; `to` listens on
  # port. Keep ports stable: they are opened on `to`'s public firewall.
  # Optional: cost (Babel rxcost, default 96, lower is preferred), mtu,
  # publicPort: the port `from` dials when `to` sits behind a NAT that maps
  #   another one on its public address to `port` (Crux, Caelum).
  # endpoint: the address `from` dials instead of `to`'s public one, for a
  #   path that does not go through the internet.
  links = [
    {
      from = "cetus";
      to = "hercules";
      port = 13231; # not 51820, which some ISPs block
    }
    {
      from = "cassiopeia";
      to = "hercules";
      port = 13232;
      mtu = 1280; # needed for Mullvad
    }
    {
      from = "lyra";
      to = "hercules";
      port = 13233;
      mtu = 1280; # needed for Mullvad
    }
    # Both dial Hercules, which has a fixed address and no NAT.
    {
      from = "caelum";
      to = "hercules";
      port = 13234;
    }
    {
      from = "crux";
      to = "hercules";
      port = 13235;
    }
    # Direct paths so traffic between these does not go round through
    # Hercules. Babel has fallback if one dies.
    {
      # TierHive's has private network between the two VPS. I'd rather use theirs.
      from = "crux";
      to = "caelum";
      port = 13236;
      endpoint = "10.21.174.69";
    }
    {
      from = "cetus";
      to = "caelum";
      port = 13237;
      publicPort = 5909;
    }
    {
      from = "cetus";
      to = "crux";
      port = 13238;
      publicPort = 5925;
    }
  ];
}
