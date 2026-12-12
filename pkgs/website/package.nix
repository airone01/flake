# feature: Zola website
{
  ai-robots-txt,
  cacert,
  lib,
  stdenvNoCC,
  zola,
  ...
}:
stdenvNoCC.mkDerivation {
  pname = "zola-website";
  version = builtins.readFile ./version.txt;

  src = ./.;

  nativeBuildInputs = [zola];

  # This needs to be run *before* the buildPhase, as Zola needs these files to build
  preBuild = ''
    install -Dm644 ${ai-robots-txt}/robots.txt templates/ai.robots.txt
  '';

  buildPhase = ''
    runHook preBuild

    SSL_CERT_FILE="${cacert}/etc/ssl/certs/ca-bundle.crt" \
      zola build -o $out

    runHook postBuild
  '';

  meta = with lib; {
    description = "My Zola website";
    homepage = "https://air1.one";
    license = licenses.mit;
  };
}
