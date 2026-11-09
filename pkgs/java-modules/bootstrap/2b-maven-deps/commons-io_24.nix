{
  fetchMavenArtifact,
  mkJavaPackage,
}:
mkJavaPackage (finalAttrs: {
  pname = "commons-io";
  version = "2.4";

  src = fetchMavenArtifact {
    groupId = "commons-io";
    artifactId = "commons-io";
    classifier = "sources";
    inherit (finalAttrs) version;
    hash = "sha256-1GNbNIu78/Fm2XKwUrxMrFsybBM77te4ocq36iK2HgE=";
  };

  unpackPhase = ''
    runHook prePatch

    jar xf ${finalAttrs.src.jar}

    runHook postPatch
  '';

  javaSourceDir = "org/apache/commons/io";
})
