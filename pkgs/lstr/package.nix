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

  cargoHash = "sha256-9Mko9xeYt5KHIcl9J0N+YhKDG0w1xV4ud0qxL8Lp5s0=";

  nativeBuildInputs = [pkg-config nix];

  # rusqlite links the system SQLite here instead of its bundled copy
  buildInputs = [libgit2 sqlite];

  meta = {
    description = "LSTR, a CI website for Nix flakes";
    license = lib.licenses.mit;
  };
}
