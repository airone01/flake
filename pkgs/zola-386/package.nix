{
  lib,
  pkgs,
  ...
}:
pkgs.stdenv.mkDerivation {
  pname = "zola.386";
  version = "unstable-04-24-2022";

  src = pkgs.fetchFromGitHub {
    owner = "lopes";
    repo = "zola.386";
    rev = "0efe65d96736e14566af445918c2602a6ec07c05";
    hash = "sha256-58P29NsNX/Zy5H60iOB7Cj6jTYQ/jZ/yheLckPUzvTI=";
  };

  patches = [
    ./0001-fix-update-macro-syntax-for-zola-0.23.x.patch
  ];

  buildPhase = ''
    runHook preBuild

    mkdir -pv $out
    cp -rv * $out

    runHook postBuild;
  '';

  meta = with lib; {
    description = "Port of BOOTSTRA.386 for Zola.";
    homepage = "https://github.com/lopes/zola.386";
    license = licenses.mit;
  };
}
