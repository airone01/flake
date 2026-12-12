{
  fetchMavenArtifact,
  javax-el_1,
  javax-jsp-api_21,
  mkJavaPackage,
  servlet-api_2,
}:
mkJavaPackage (finalAttrs: {
  pname = "taglibs-specs";
  version = "1.2.5";

  src = fetchMavenArtifact {
    groupId = "org.apache.taglibs";
    artifactId = "taglibs-standard-spec";
    classifier = "sources";
    inherit (finalAttrs) version;
    hash = "sha256-14IC19vAjKLCG1OAgLONRkSJitdP+hKeur3omjVCLlY=";
  };

  unpackPhase = ''
    runHook prePatch

    jar xf ${finalAttrs.src.jar}

    runHook postPatch
  '';

  javaRelease = 8;

  classpath = [javax-el_1 javax-jsp-api_21 servlet-api_2];

  javaSourceDir = "javax/servlet";
})
