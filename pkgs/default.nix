# heavily inspired by sioodmy's dotfiles
# https://github.com/sioodmy/dotfiles/blob/9551ed3112fe6e8ce26700ef63493cb51bc20ecc/user/default.nix
{
  inputs,
  system,
}: let
  pkgs = inputs.nixpkgs.legacyPackages.${system}.extend (import ../overlays {inherit inputs;});
in {
  inherit (pkgs) ai-robots-txt cv fmath grout initomatic lstr mcheads mek-sans monomek noctalia niri nvim nvim-full wallpapers website zola-386;
  javaTools = pkgs.callPackage ./java-modules/bootstrap {};
}
