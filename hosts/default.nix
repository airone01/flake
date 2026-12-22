# https://github.com/sioodmy/dotfiles/blob/9551ed3112fe6e8ce26700ef63493cb51bc20ecc/hosts/default.nix
# Largely inspired by sioodmy's dotfiles.
{
  nixpkgs,
  inputs,
}: let
  mkHost = system: hostName: mainUser: let
    lib = nixpkgs.legacyPackages.${system}.lib;
  in
    nixpkgs.lib.nixosSystem {
      specialArgs = {inherit inputs mainUser;};
      modules = [
        {
          # wins over modules that set one, like the TierHive one ("")
          networking.hostName = lib.mkOverride 90 hostName;
          nixpkgs.hostPlatform = lib.mkDefault system;
          nixpkgs.overlays = [
            (import ../overlays {inherit inputs;})
          ];
        }
        ../mods/core
        ./${hostName}/configuration.nix
        ./${hostName}/hardware-configuration.nix
      ];
    };
in {
  cassiopeia = mkHost "x86_64-linux" "cassiopeia" "r1";
  cetus = mkHost "x86_64-linux" "cetus" "rack";
  lyra = mkHost "x86_64-linux" "lyra" "user";

  hercules = mkHost "aarch64-linux" "hercules" "rack";

  # DN42 entry points
  caelum = mkHost "x86_64-linux" "caelum" "rack";
  crux = mkHost "x86_64-linux" "crux" "rack";
}
