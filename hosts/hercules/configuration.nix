{lib, ...}: let
  mesh = import ../../mods/net/mesh/lib.nix {inherit lib;};
  registryNodes = (import ../../mods/net/mesh/registry.nix).nodes;
  cetusIPv4 = registryNodes.cetus.ipv4;
  herculesIPv4 = registryNodes.hercules.ipv4;
in {
  imports = [
    ../../mods/user-env.nix
    ../../mods/srv/ssh.nix
    ../../mods/srv/builder.nix
    ../../mods/srv/hercules-ci.nix
    ../../mods/srv/traefik.nix
    ../../mods/srv/uppies
    (import ../../mods/srv/anubis.nix {enableTraefik = true;})
    (import ../../mods/srv/website.nix {
      enableAnubis = true;
      enableTraefik = true;
    })
    (import ../../mods/net/mesh {})
  ];

  networking.hostName = "hercules";
  system.stateVersion = "24.05"; # never change this
  time.timeZone = "Europe/Paris";

  services.uppies = {
    address = herculesIPv4;
    enable = true;
  };
  systemd.services.uppies = {
    after = ["mesh-address.service"];
    wants = ["mesh-address.service"];
  };
  networking.firewall.interfaces = mesh.allowTCP "hercules" [8080];

  services.traefik.dynamicConfigOptions.http = let
    statusPath = slug:
      lib.concatStringsSep " || " [
        "Path(`/`)"
        "Path(`/s/${slug}`)"
        "PathPrefix(`/s/${slug}/`)"
        "PathPrefix(`/static/`)"
        "Path(`/theme.css`)"
        "Path(`/favicon.ico`)"
        "Path(`/logo`)"
        "Path(`/robots.txt`)"
      ];
  in {
    routers = {
      searchix = {
        rule = "Host(`searchix.air1.one`)";
        service = "searchix";
        entryPoints = ["websecure"];
        tls.certResolver = "le";
      };
      gitea = {
        rule = "Host(`git.air1.one`)";
        service = "gitea";
        entryPoints = ["websecure"];
        tls.certResolver = "le";
      };
      lstr = {
        rule = "Host(`lstr.air1.one`)";
        service = "lstr";
        entryPoints = ["websecure"];
        tls.certResolver = "le";
      };
      mcheads = {
        rule = "Host(`mc.air1.one`)";
        service = "mcheads";
        entryPoints = ["websecure"];
        tls.certResolver = "le";
      };
      ftstatus = {
        rule = "Host(`42status.air1.one`) && Method(`GET`) && (${statusPath "ft"})";
        service = "uppies";
        entryPoints = ["websecure"];
        tls.certResolver = "le";
      };
      status = {
        rule = "Host(`status.air1.one`) && Method(`GET`) && (${statusPath "main"})";
        service = "uppies";
        entryPoints = ["websecure"];
        tls.certResolver = "le";
      };
    };
    services = {
      searchix.loadBalancer.servers = [{url = "http://${cetusIPv4}:3033";}];
      gitea.loadBalancer.servers = [{url = "http://${cetusIPv4}:3031";}];
      mcheads.loadBalancer.servers = [{url = "http://${cetusIPv4}:8080";}];
      lstr.loadBalancer.servers = [{url = "http://${cetusIPv4}:8433";}];
      uppies.loadBalancer.servers = [{url = "http://${herculesIPv4}:8080";}];
    };
  };

  users.users = {
    root.openssh.authorizedKeys.keys = [
      "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAILrsNjp641wst+zLOMlTFqQTIEUi08D5yM3AKp5+LpYL r1@cassiopeia"
      "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIE8rcV4x9s3V8X4QbwRZFEdKX+ddRXBFGE2fnk68hoAn user@lyra"
    ];

    rack.openssh.authorizedKeys.keys = [
      "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAILrsNjp641wst+zLOMlTFqQTIEUi08D5yM3AKp5+LpYL r1@cassiopeia"
      "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIE8rcV4x9s3V8X4QbwRZFEdKX+ddRXBFGE2fnk68hoAn user@lyra"
    ];
  };

  boot.loader = {
    systemd-boot.enable = true;
    efi.canTouchEfiVariables = true;
  };
}
