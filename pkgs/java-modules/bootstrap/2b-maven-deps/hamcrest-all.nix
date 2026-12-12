{
  easymock_33,
  fetchMavenArtifact,
  mkJavaPackage,
  qdox_1,
}:
mkJavaPackage (finalAttrs: {
  pname = "hamcrest-all";
  version = "1.3";

  src = fetchMavenArtifact {
    groupId = "org.hamcrest";
    artifactId = "hamcrest-all";
    classifier = "sources";
    inherit (finalAttrs) version;
    hash = "sha256-xTU1w9JbW/CwCjJKVYPH3S/tD6bRu8Yi4t7EYMJPqrM=";
  };

  unpackPhase = ''
    runHook prePatch

    jar xf ${finalAttrs.src.jar}

    runHook postPatch
  '';

  classpath = [easymock_33 qdox_1];

  javaSourceDir = "org/hamcrest";
})
