{
  fetchMavenArtifact,
  mkJavaPackage,
  xml-apis_130,
  xml-resolver,
}:
mkJavaPackage (finalAttrs: {
  pname = "xalan-serlializer";
  version = "2.7.2";

  src = fetchMavenArtifact {
    groupId = "xalan";
    artifactId = "serializer";
    classifier = "sources";
    inherit (finalAttrs) version;
    hash = "sha256-FfiLceMoF8a01Zd9VK0v4bGOgqirmh1oylaPsKq7KuY=";
  };

  unpackPhase = ''
    runHook prePatch

    jar xf ${finalAttrs.src.jar}

    runHook postPatch
  '';

  classpath = [xml-apis_130 xml-resolver];

  javaSourceDir = "org/apache";
})
