# The mesh: every host, every WireGuard link between them, and their addresses.
# This is the only file to touch to add a host, a link, or (later) a DN42 peer.
# See ./default.nix for how it becomes interfaces and routes.
{
  # Ranges the mesh's routing protocol accepts routes for (one, or a list).
  # Hosts get one stable /32 and /128 out of them, on `lo`, so they keep their
  # address whatever link the traffic takes.
  # Renumbering to the DN42 allocation (AS4242421134), in three deploys:
  #   1. (now) both ranges, every host keeps its old address as main and
  #      gets its new one as secondary.
  #   2. swap them: the new address becomes main, the old one secondary;
  #      move the deploy hostname and the remote builder to the new one.
  #   3. drop the old range and the secondary addresses.
  # Deploy every host at each step before starting the next one.
  prefixes = {
    ipv4 = ["10.100.0.0/24" "172.22.93.32/27"];
    ipv6 = ["fdd1:a4a0:c0ed::/48" "fd32:6588:2f58::/48"];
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
      ipv4 = "10.100.0.1";
      ipv6 = "fdd1:a4a0:c0ed::1";
      secondary = {
        ipv4 = "172.22.93.33";
        ipv6 = "fd32:6588:2f58::1";
      };
      endpoint = "air1.one";
      publicKey = "j9diCNMlehtrvDgCnQfMS0qI2Q/b7Wbo5HRBIUSMUV4=";
      sopsFile = ../../../secrets/wireguard-hercules.yaml;
    };
    cetus = {
      id = 2;
      router = false;
      ipv4 = "10.100.0.2";
      ipv6 = "fdd1:a4a0:c0ed::2";
      secondary = {
        ipv4 = "172.22.93.34";
        ipv6 = "fd32:6588:2f58::2";
      };
      publicKey = "nVwD5clPmYIMsV/kNaQn8z8I7QJVb4M5aXLN+f3LjgI=";
      sopsFile = ../../../secrets/wireguard-cetus.yaml;
    };
    # The laptops have no SSH host key, so sops-nix cannot decrypt there.
    cassiopeia = {
      id = 3;
      router = false;
      ipv4 = "10.100.0.3";
      ipv6 = "fdd1:a4a0:c0ed::3";
      secondary = {
        ipv4 = "172.22.93.35";
        ipv6 = "fd32:6588:2f58::3";
      };
      publicKey = "uCDMQ0o3pV1nAFKKYf9Kh++LHm/VLw1NI5yz7gn8/zI=";
      privateKeyFile = "/var/lib/wireguard/mesh.key";
    };
    lyra = {
      id = 4;
      router = false;
      ipv4 = "10.100.0.4";
      ipv6 = "fdd1:a4a0:c0ed::4";
      secondary = {
        ipv4 = "172.22.93.36";
        ipv6 = "fd32:6588:2f58::4";
      };
      publicKey = null;
      privateKeyFile = "/var/lib/wireguard/mesh.key";
    };
  };

  # Point-to-point links, one WireGuard interface each (named wg-<peer> on
  # both sides). `from` dials `to` at `to`'s endpoint:port; `to` listens on
  # port. Keep ports stable: they are opened on `to`'s public firewall.
  # Optional: cost (Babel rxcost, default 96, lower is preferred), mtu.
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
  ];
}
