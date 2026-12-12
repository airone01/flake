{
  fetchMavenArtifact,
  javax-el_1,
  mkJavaPackage,
  servlet-api_2,
}:
mkJavaPackage (finalAttrs: {
  pname = "javax-jsp-api";
  version = "2.1";

  src = fetchMavenArtifact {
    groupId = "javax.servlet.jsp";
    artifactId = "jsp-api";
    classifier = "sources";
    inherit (finalAttrs) version;
    hash = "sha256-bjWyPrnyhsCfmvJbqoQgvqdS2cMMCfto0UhgW3FARZk=";
  };

  unpackPhase = ''
    runHook prePatch

    jar xf ${finalAttrs.src.jar}

    runHook postPatch
  '';

  javaRelease = 8;

  classpath = [javax-el_1 servlet-api_2];

  javaSourceDir = "javax/servlet/jsp";
})
