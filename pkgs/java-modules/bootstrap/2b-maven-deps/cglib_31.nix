# TODO: Figure out bytecode deps
{
  ant,
  fetchMavenArtifact,
  jdk8,
  stdenvNoCC,
}:
stdenvNoCC.mkDerivation (finalAttrs: {
  pname = "cglib";
  version = "3.1";

  src = fetchMavenArtifact {
    groupId = "cglib";
    artifactId = "cglib";
    classifier = "sources";
    inherit (finalAttrs) version;
    hash = "sha256-OG+aVa6P7Tz4AU8sIDRM6c4FzS5PpGfl5NgCers9Yus=";
  };

  nativeBuildInputs = [ant jdk8];

  unpackPhase = ''
    runHook prePatch

    jar xf ${finalAttrs.src.jar}

    runHook postPatch
  '';

  buildPhase = ''
    runHook preBuild

    export CLASSPATH="${jdk8}/lib/openjdk/lib/tools.jar''${CLASSPATH:+:$CLASSPATH}"
    ant jar

    runHook postBuild
  '';

  installPhase = ''
    runHook preInstall

    install -Dm 644 dist/cglib-${finalAttrs.version}.jar $out/share/java/cglib-${finalAttrs.version}.jar
    install -Dm 644 dist/cglib-nodep-${finalAttrs.version}.jar $out/share/java/cglib-nodep-${finalAttrs.version}.jar
    ln -s $out/share/java/cglib-${finalAttrs.version}.jar $out/share/java/cglib.jar

    runHook postInstall
  '';
})
