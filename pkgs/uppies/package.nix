{
  buildGoModule,
  fetchFromGitHub,
  lib,
  nix-update-script,
  versionCheckHook,
}:
buildGoModule (finalAttrs: {
  pname = "uppies";
  version = "1.0.0";

  src = fetchFromGitHub {
    owner = "schmayterling";
    repo = "uppies";
    tag = "v${finalAttrs.version}";
    hash = "sha256-JSoXIJBMwWny2r68Y78s4NCN6K0trpfYQMhSX/vTrEA=";
  };

  vendorHash = "sha256-l89xPkqAT49euuR11r6OnkMa8XYZF25suUBmEoC+TDQ=";

  nativeInstallCheckInputs = [versionCheckHook];

  preCheck = ''
    export HOME="$TMPDIR"
  '';
  checkFlags = [
    # Skip a test that depends on network
    "-skip=^TestRunDNS$"
  ];

  # The demo module (https://tryuppies.ryana.dev/) is not needed
  excludedPackages = ["demo"];

  passthru.updateScript = nix-update-script {};

  meta = {
    description = "The cute and fast uptime monitor";
    mainProgram = "uppies";
    homepage = "https://github.com/schmayterling/uppies";
    changelog = "https://github.com/schmayterling/uppies/releases/tag/${finalAttrs.src.tag}";
    license = lib.licenses.mit;
    maintainer = with lib.maintainers; [airone01];
    platforms = lib.platforms.linux;
  };
})
