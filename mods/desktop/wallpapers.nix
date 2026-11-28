# feature: Wallpapers and profile picture configuration
{pkgs, ...}: let
  mkHomeFile = {
    path,
    source,
  }: ''L+ "%h/${path}" - - - - ${source}'';

  face = mkHomeFile {
    path = ".face";
    source = pkgs.fetchurl {
      url = "https://github.com/airone01.png";
      sha256 = "sha256-fFNmnu+/K8Isj8Ga/3za5kgw+HFYbYCvRGt2xq6PcJU=";
    };
  };

  wallpapers = mkHomeFile {
    path = "Pictures/Wallpapers";
    source = "${pkgs.wallpapers}/wallpapers";
  };
in {
  systemd.user.tmpfiles.rules = [face wallpapers];
}
