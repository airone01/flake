{
  lib,
  libgit2,
  nix,
  pkg-config,
  rustPlatform,
}:
rustPlatform.buildRustPackage {
  pname = "lstr";
  version = (lib.importTOML ./Cargo.toml).package.version;

  src = ./.;

  cargoHash = "sha256-tDZ4VLFo+PJd1jiN0eHgQom1ukozzfdIxgI8DIJLpFE=";

  nativeBuildInputs = [pkg-config nix];

  buildInputs = [libgit2];

  meta = {
    description = "A CI program for Nix, tailored to my use";
    license = lib.licenses.mit;
  };
}
