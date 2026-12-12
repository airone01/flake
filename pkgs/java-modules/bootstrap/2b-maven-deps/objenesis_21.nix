{
  fetchMavenArtifact,
  mkJavaPackage,
}:
mkJavaPackage (finalAttrs: {
  pname = "objenesis";
  version = "2.1";

  src = fetchMavenArtifact {
    groupId = "org.objenesis";
    artifactId = "objenesis";
    classifier = "sources";
    inherit (finalAttrs) version;
    hash = "sha256-ZReNpyV4xAo3y9iNB9KiHdJA1hhv5n8fwGbR/LrAADs=";
  };

  unpackPhase = ''
    runHook prePatch

    jar xf ${finalAttrs.src.jar}

    runHook postPatch
  '';

  javaSourceDir = "org/objenesis";
})
