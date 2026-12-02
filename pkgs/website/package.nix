# feature: Zola website
{
  ai-robots-txt,
  cacert,
  lib,
  stdenvNoCC,
  zola,
  zola-386,
  ...
}:
stdenvNoCC.mkDerivation {
  pname = "zola-website";
  version = builtins.readFile ./version.txt;

  src = ./.;

  nativeBuildInputs = [zola];

  zolaTheme = zola-386.overrideAttrs (prev: {
    patches = (prev.patches or []) ++ [./0002-fix-index.html-main-blog-page.patch];
  });

  buildPhase = ''
    runHook preBuild

    SSL_CERT_FILE="${cacert}/etc/ssl/certs/ca-bundle.crt" \
      zola build -o $out

    runHook postBuild
  '';

  installPhase = ''
    runHook preInstall

    find "$zolaTheme" -type f -exec \
      install -Dvm 666 "{}" "themes/zola.386" \;
    install -Dvm 644 ${ai-robots-txt}/robots.txt templates/ai.robots.txt

    runHook postInstall
  '';

  meta = with lib; {
    description = "My Zola website";
    homepage = "https://air1.one";
    license = licenses.mit;
  };
}
