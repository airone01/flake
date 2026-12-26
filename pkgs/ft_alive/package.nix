{
  lib,
  buildGoModule,
}:
buildGoModule {
  pname = "ft_alive";
  version = lib.strings.trim (builtins.readFile ./version.txt);

  src = ./.;

  # Pure standard library, nothing to vendor.
  vendorHash = null;

  ldflags = ["-s" "-w"];

  meta = {
    description = "Watches whether 42 campus infrastructure is really up, via live login sessions in the 42 API";
    maintainers = [lib.maintainers.airone01];
    license = lib.licenses.mit;
    mainProgram = "ft_alive";
    platforms = lib.platforms.unix;
  };
}
