{
  config,
  lib,
  pkgs,
  ...
}: let
  mesh = import ../../mods/net/mesh/lib.nix {inherit lib;};
in {
  imports = [
    ../../mods/user-env.nix
    ../../mods/sys/virt.nix
    ../../mods/srv/ssh.nix
    ../../mods/srv/builder.nix
    # aarch64 builds go to Hercules. Cetus has no user key: the root
    # nix-daemon authenticates with the host key instead.
    (import ../../mods/sys/remote-builders.nix {sshKey = "/etc/ssh/ssh_host_ed25519_key";})
    (import ../../mods/srv/anubis.nix {})
    ../../mods/srv/hercules-ci.nix
    (import ../../mods/srv/gitea.nix {enableAnubis = true;})
    (import ../../mods/srv/searchix.nix {enableAnubis = true;})
    ../../mods/srv/mcheads.nix
    (import ../../mods/net/mesh {})
    ../../mods/srv/lstr.nix
  ];

  networking = {
    hostName = "cetus";
    hostId = "c2bd1785";

    interfaces.eno1.wakeOnLan.enable = true;

    # Behind Hercules' traefik, reachable from the mesh only
    firewall.interfaces = mesh.allowTCP config.networking.hostName [
      3031 # Anubis (gitea)
      3033 # Anubis (searchix)
      8080 # MCHeads
    ];
  };
  system.stateVersion = "25.05"; # never change this
  time.timeZone = "Europe/Paris";

  systemd.services.nix-daemon.serviceConfig = {
    MemoryMax = "20G"; # prevent nix from killing server
    MemorySwapMax = "2G";
  };

  systemd.services.hercules-ci-agent = {
    environment = {
      # try to fix c++ mem fragmentation by injecting jemalloc to replace the
      # glibc allocator
      # https://github.com/jemalloc/jemalloc
      LD_PRELOAD = "${pkgs.jemalloc}/lib/libjemalloc.so";
    };

    serviceConfig = {
      # kill service on too much mem use anyway
      MemoryMax = "16G";
      MemorySwapMax = "0";
    };
  };

  users.users = {
    root.openssh.authorizedKeys.keys = [
      "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIHlRI2ynQ1ZAJWVWlk/Obhcbl+IIBDnMjvZDlWqSMvw8 rack@hercules"
      "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAILrsNjp641wst+zLOMlTFqQTIEUi08D5yM3AKp5+LpYL r1@cassiopeia"
      "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIE8rcV4x9s3V8X4QbwRZFEdKX+ddRXBFGE2fnk68hoAn user@lyra"
    ];

    rack.openssh.authorizedKeys.keys = [
      "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIHlRI2ynQ1ZAJWVWlk/Obhcbl+IIBDnMjvZDlWqSMvw8 rack@hercules"
      "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAILrsNjp641wst+zLOMlTFqQTIEUi08D5yM3AKp5+LpYL r1@cassiopeia"
      "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIE8rcV4x9s3V8X4QbwRZFEdKX+ddRXBFGE2fnk68hoAn user@lyra"
    ];
  };

  # check for zfs errors periodically
  services.zfs.autoScrub.enable = true;

  boot = {
    zfs.forceImportRoot = false;

    loader = {
      systemd-boot.enable = true;
      efi.canTouchEfiVariables = true;
    };
  };
}
