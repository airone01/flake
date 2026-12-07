{
  lib,
  libgit2,
  nix,
  pkg-config,
  rustPlatform,
  sqlite,
}:
rustPlatform.buildRustPackage {
  pname = "lstr";
  version = (lib.importTOML ./Cargo.toml).package.version;

  src = ./.;

  cargoHash = "sha256-mLJr/3B44u1bYOsxQ5ldAHPfwV44v88CHTsTVyMsSQM=";

  nativeBuildInputs = [pkg-config nix];

  # rusqlite links the system SQLite here instead of its bundled copy
  buildInputs = [libgit2 sqlite];

  meta = {
    description = "LSTR, a CI website for Nix flakes";
    license = lib.licenses.mit;
  };
}
