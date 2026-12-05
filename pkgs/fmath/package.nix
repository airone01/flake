{
  lib,
  buildGoModule,
}:
buildGoModule {
  pname = "fmath";
  version = builtins.readFile ./version.txt;

  src = ./.;

  vendorHash = "sha256-7Ff3khKc1fjcYIaQA1ajQluXHZViKp2fPAa/qxVTnJw=";

  meta = {
    description = "A TUI to train fast mental math tricks";
    maintainers = [lib.maintainers.airone01];
    license = lib.licenses.mit;
    mainProgram = "fmath";
  };
}
