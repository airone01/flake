{
  fetchurl,
  hamcrestCore,
  jdk,
  junit4,
  makeWrapper,
  stdenvNoCC,
}:
stdenvNoCC.mkDerivation (finalAttrs: {
  pname = "ant";
  version = "1.10.15";
  __structuredAttrs = true;

  src = fetchurl {
    url = "mirror://apache/ant/source/apache-ant-${finalAttrs.version}-src.tar.bz2";
    hash = "sha256-WPU+khKoAFW/FOknicf1BCBqs1uLw5dfo7cocg2A79c=";
  };

  nativeBuildInputs = [
    jdk
    makeWrapper
  ];

  postPatch = ''
    rm -f lib/optional/junit-*.jar lib/optional/hamcrest-*.jar
    cp ${junit4}/share/java/junit-*.jar lib/optional/
    cp ${hamcrestCore}/share/java/hamcrest-*.jar lib/optional/
  '';

  buildPhase = ''
    runHook preBuild

    # build.sh bootstraps a small Ant with javac, then uses it to build the
    # final Ant.
    sh build.sh

    runHook postBuild
  '';

  installPhase = ''
    runHook preInstall

    cd dist
    find lib -type f -exec \
      install -Dvm644 "{}" "$out/share/ant/{}" \;
    find bin -type f -exec \
      install -Dvm755 "{}" "$out/share/ant/{}" \;
    install -Dvm644 lib/ant.jar $out/share/java/ant-${finalAttrs.version}.jar
    ln -sv $out/share/java/ant-${finalAttrs.version}.jar $out/share/java/ant.jar

    # Windows files are not needed
    find $out -type f \( -name '*.bat' -o -name '*.cmd' \) -exec rm -vf "{}" \;

    makeWrapper $out/share/ant/bin/ant $out/bin/ant \
      --set ANT_HOME $out/share/ant \
      --set-default JAVA_HOME ${jdk.home}

    runHook postInstall
  '';

  strictDeps = true;
})
