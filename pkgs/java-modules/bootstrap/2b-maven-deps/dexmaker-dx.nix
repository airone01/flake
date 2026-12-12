{
  fetchMavenArtifact,
  mkJavaPackage,
}:
mkJavaPackage (finalAttrs: {
  pname = "dexmaker-dx";
  version = "1.2";

  src = fetchMavenArtifact {
    groupId = "com.google.dexmaker";
    artifactId = "dexmaker-dx";
    classifier = "sources";
    inherit (finalAttrs) version;
    hash = "sha256-3Jl5QgP/ihn7Xj+XMCoriVKemY7m70C9K4R5nmI97l4=";
  };

  unpackPhase = ''
    runHook prePatch

    jar xf ${finalAttrs.src.jar}

    runHook postPatch
  '';

  classpath = [];

  javaSourceDir = "com/android/dx";
})
