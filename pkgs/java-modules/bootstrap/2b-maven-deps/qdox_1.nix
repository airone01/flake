{
  ant,
  fetchMavenArtifact,
  junit4,
  mkJavaPackage,
}:
mkJavaPackage (finalAttrs: {
  pname = "qdox";
  version = "1.12.1";

  src = fetchMavenArtifact {
    groupId = "com.thoughtworks.qdox";
    artifactId = "qdox";
    classifier = "sources";
    inherit (finalAttrs) version;
    hash = "sha256-1PVkwZbVpIoMYWdY/F6630zfZsV6zs6N0MVtJTBejkI=";
  };

  unpackPhase = ''
    runHook prePatch

    jar xf ${finalAttrs.src.jar}

    runHook postPatch
  '';

  classpath = [ant junit4];

  javaSourceDir = "com/thoughtworks/qdox";
})
