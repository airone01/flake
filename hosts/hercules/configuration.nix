_: let
  cetus = (import ../../mods/net/mesh/registry.nix).nodes.cetus.ipv4;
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

  services.uppies.enable = true;

  services.traefik.dynamicConfigOptions.http = {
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
    };
    services = {
      searchix.loadBalancer.servers = [{url = "http://${cetus}:3033";}]; # Anubis on Cetus
      gitea.loadBalancer.servers = [{url = "http://${cetus}:3031";}]; # Anubis on Cetus
      mcheads.loadBalancer.servers = [{url = "http://${cetus}:8080";}]; # MCHeads on Cetus
      lstr.loadBalancer.servers = [{url = "http://${cetus}:8433";}]; # lstr CI on Cetus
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
