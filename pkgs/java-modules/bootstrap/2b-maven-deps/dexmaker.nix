{
  dexmaker-dx,
  fetchMavenArtifact,
  mkJavaPackage,
}:
mkJavaPackage (finalAttrs: {
  pname = "dexmaker";
  version = "1.2";

  src = fetchMavenArtifact {
    groupId = "com.google.dexmaker";
    artifactId = "dexmaker";
    classifier = "sources";
    inherit (finalAttrs) version;
    hash = "sha256-FO7ZizdqAnRZeTJNfd8JFFe+8hQpULxkJ0e5pyBSUTM=";
  };

  unpackPhase = ''
    runHook prePatch

    jar xf ${finalAttrs.src.jar}

    runHook postPatch
  '';

  classpath = [dexmaker-dx];

  javaSourceDir = "com/google/dexmaker";
})
