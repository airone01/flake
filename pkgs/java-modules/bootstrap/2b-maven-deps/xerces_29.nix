{
  fetchMavenArtifact,
  mkJavaPackage,
  xml-apis_130,
}:
mkJavaPackage (finalAttrs: {
  pname = "xerces";
  version = "2.9.1";

  src = fetchMavenArtifact {
    groupId = "xerces";
    artifactId = "xercesImpl";
    classifier = "sources";
    inherit (finalAttrs) version;
    hash = "sha256-rUrC7HwtrnrrU9jrDLrwd9R0oENEt5CdKJuKPWL4Q20=";
  };

  unpackPhase = ''
    runHook prePatch

    jar xf ${finalAttrs.src.jar}

    runHook postPatch
  '';

  javaRelease = 8;

  classpath = [xml-apis_130];

  javaSourceDir = "org/apache/taglibs/standard";
})
