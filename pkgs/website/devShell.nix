{pkgs}:
pkgs.mkShell {
  nativeBuildInputs = with pkgs; [mek-sans grout];

  buildInputs = with pkgs; [zola];

  shellHook = ''
    install -Dm644 ${pkgs.ai-robots-txt}/robots.txt \
      "$(git rev-parse --show-toplevel)/pkgs/website/templates/ai.robots.txt"
  '';
}
