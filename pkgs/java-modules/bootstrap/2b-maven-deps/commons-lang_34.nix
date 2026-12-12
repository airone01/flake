{
  commons-io_24,
  easymock_33,
  hamcrest-all,
  fetchMavenArtifact,
  junit4,
  mkJavaPackage,
}:
mkJavaPackage (finalAttrs: {
  pname = "commons-lang";
  version = "3.4";

  src = fetchMavenArtifact {
    groupId = "org.apache.commons";
    artifactId = "commons-lang3";
    classifier = "sources";
    inherit (finalAttrs) version;
    hash = "sha256-Rwnxap4Pj9g64VUIPWMETiMEWqyPbwGDotsJ9JJJGxI=";
  };

  unpackPhase = ''
    runHook prePatch

    jar xf ${finalAttrs.src.jar}

    runHook postPatch
  '';

  javaRelease = 8;

  classpath = [commons-io_24 easymock_33 hamcrest-all junit4];

  # encoding = "ISO-8859-1";
  javaSourceDir = "org/apache/commons/lang";
})
