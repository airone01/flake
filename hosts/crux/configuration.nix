# Gravelines VPS: DN42 entry point, a router of the mesh.
# Behind the provider's NAT: only the ports it maps are reachable from outside,
# each on a random public port.
{pkgs, ...}: {
  imports = [
    ../../mods/hardware/tierhive.nix
    (import ../../mods/net/mesh {})
  ];

  environment.systemPackages = [pkgs.rsync];

  system.stateVersion = "26.05"; # never change this
  time.timeZone = "Europe/Paris";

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
}
