{
  commons-lang_34,
  fetchMavenArtifact,
  jna_42,
  jna-platform_42,
  junit4,
  mkJavaPackage,
}:
mkJavaPackage (finalAttrs: {
  pname = "bcel";
  version = "6.0";

  src = fetchMavenArtifact {
    groupId = "org.apache.bcel";
    artifactId = "bcel";
    classifier = "sources";
    inherit (finalAttrs) version;
    hash = "sha256-FfiLcrMoF8a01Zr9VK0v4bGOgqirmh1oylaPsKq7KuY=";
  };

  unpackPhase = ''
    runHook prePatch

    jar xf ${finalAttrs.src.jar}

    runHook postPatch
  '';

  classpath = [commons-lang_34 jna_42 jna-platform_42 junit4];

  javaSourceDir = "org/apache";
})
