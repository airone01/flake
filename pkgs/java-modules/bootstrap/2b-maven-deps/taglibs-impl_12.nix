{
  fetchMavenArtifact,
  javax-el_1,
  javax-jsp-api_21,
  mkJavaPackage,
  servlet-api_2,
  taglibs-spec_12,
  xalan,
}:
mkJavaPackage (finalAttrs: {
  pname = "taglibs-impl";
  version = "1.2.5";

  src = fetchMavenArtifact {
    groupId = "org.apache.taglibs";
    artifactId = "taglibs-standard-impl";
    classifier = "sources";
    inherit (finalAttrs) version;
    hash = "sha256-rUUC7HwtwnkrU9jQDLOwd9R0oENEt5CdKJuKPWL4Q20=";
  };

  unpackPhase = ''
    runHook prePatch

    jar xf ${finalAttrs.src.jar}

    runHook postPatch
  '';

  javaRelease = 8;

  classpath = [javax-el_1 javax-jsp-api_21 servlet-api_2 taglibs-spec_12 xalan];

  javaSourceDir = "org/apache/taglibs/standard";

  excludeSourcePatterns = [
    # In case of not bundling with Xalan, uncomment this
    # "org/apache/taglibs/standard/tag/common/xml/*.java"
  ];
})
