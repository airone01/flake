{
  fetchMavenArtifact,
  mkJavaPackage,
}:
mkJavaPackage (finalAttrs: {
  pname = "javax-el";
  version = "1.0";

  src = fetchMavenArtifact {
    groupId = "javax.el";
    artifactId = "el-api";
    classifier = "sources";
    inherit (finalAttrs) version;
    hash = "sha256-IwSHc4PibdM36Zyf/XhjEyaLVV0V5zUv3OybvuVI5YU=";
  };

  unpackPhase = ''
    runHook prePatch

    jar xf ${finalAttrs.src.jar}

    runHook postPatch
  '';

  javaRelease = 8;

  javaSourceDir = "javax/el";
})
