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

  cargoLock.lockFile = ./Cargo.lock;

  nativeBuildInputs = [pkg-config nix];

  # rusqlite links the system SQLite here instead of its bundled copy
  buildInputs = [libgit2 sqlite];

  meta = {
    description = "LSTR, a CI website for Nix flakes";
    license = lib.licenses.mit;
  };
}
