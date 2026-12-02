{pkgs}:
pkgs.mkShell {
  nativeBuildInputs = with pkgs; [mek-sans grout];

  buildInputs = with pkgs; [zola];
}
