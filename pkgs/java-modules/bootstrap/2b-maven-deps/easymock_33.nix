# TODO: Optional deps
{
  cglib_31,
  dexmaker,
  fetchMavenArtifact,
  junit4,
  mkJavaPackage,
  objenesis_21,
}:
mkJavaPackage (finalAttrs: {
  pname = "easymock";
  version = "3.3.1";

  src = fetchMavenArtifact {
    groupId = "org.easymock";
    artifactId = "easymock";
    classifier = "sources";
    inherit (finalAttrs) version;
    hash = "sha256-KsJlRt/q53wzfVKdLSfWszE8ZeRqdCFQXhcknoDP/dQ=";
  };

  unpackPhase = ''
    runHook prePatch

    jar xf ${finalAttrs.src.jar}

    runHook postPatch
  '';

  classpath = [cglib_31 dexmaker junit4 objenesis_21];

  javaSourceDir = "org/easymock";
})
