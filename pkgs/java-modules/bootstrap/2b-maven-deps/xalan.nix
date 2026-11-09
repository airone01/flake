{
  fetchMavenArtifact,
  mkJavaPackage,
  xalan-serlializer_272,
  xerces_291,
}:
mkJavaPackage (finalAttrs: {
  pname = "taglibs-impl";
  version = "2.7.2";

  src = fetchMavenArtifact {
    groupId = "xalan";
    artifactId = "xalan";
    classifier = "sources";
    inherit (finalAttrs) version;
    hash = "sha256-rUrC7HwtwnrrU9jQDLrwd9R0oENEt5CdKJuKPWL4Q20=";
  };

  unpackPhase = ''
    runHook prePatch

    jar xf ${finalAttrs.src.jar}

    runHook postPatch
  '';

  javaRelease = 8;

  classpath = [xalan-serlializer_272 xerces_291];

  javaSourceDir = "org/apache/taglibs/standard";
})
