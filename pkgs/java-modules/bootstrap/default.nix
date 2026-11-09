{
  fetchFromGitHub,
  lib,
  newScope,
  stdenv,
}: let
  baseScope = lib.makeScope newScope (self: {
    inherit stdenv fetchFromGitHub;

    mkJavaPackage = self.callPackage ../mk-java-package.nix {};
    hamcrestCore = self.callPackage ./0-base/hamcrest-core.nix {};
  });

  junitScope = lib.makeScope newScope (self: {
    inherit stdenv fetchFromGitHub;
    inherit (baseScope) mkJavaPackage hamcrestCore;

    junit4 = self.callPackage ./1-junit/junit4.nix {};
  });

  antScope = lib.makeScope newScope (self: {
    inherit (baseScope) hamcrestCore;
    inherit (junitScope) junit4;

    ant = self.callPackage ./2-ant/ant.nix {};
  });

  jaxenScope = lib.makeScope newScope (self: {
    inherit (baseScope) mkJavaPackage;
    inherit (antScope) ant;

    dom4j_14 = self.callPackage ./2a-jaxen/dom4j_14.nix {};
    dom4j_15 = self.callPackage ./2a-jaxen/dom4j_15.nix {};
    dom4j_161 = self.callPackage ./2a-jaxen/dom4j_161.nix {};
    isorelax_2002 = self.callPackage ./2a-jaxen/isorelax_2002.nix {};
    isorelax_2003 = self.callPackage ./2a-jaxen/isorelax_2003.nix {};
    jaxen_10 = self.callPackage ./2a-jaxen/jaxen_10.nix {};
    jaxen_11-beta-2 = self.callPackage ./2a-jaxen/jaxen_11-beta-2.nix {};
    jaxen_11-beta-4 = self.callPackage ./2a-jaxen/jaxen_11-beta-4.nix {};
    jaxen_11-beta-6 = self.callPackage ./2a-jaxen/jaxen_11-beta-6.nix {};
    jaxen_11-beta-9 = self.callPackage ./2a-jaxen/jaxen_11-beta-9.nix {};
    jdom_10 = self.callPackage ./2a-jaxen/jdom_10.nix {};
    msv_2002 = self.callPackage ./2a-jaxen/msv_2002.nix {};
    relaxng-datatype_2002 = self.callPackage ./2a-jaxen/relaxng-datatype_2002.nix {};
    saxpath = self.callPackage ./2a-jaxen/saxpath.nix {};
    xsdlib_2006 = self.callPackage ./2a-jaxen/xsdlib_2006.nix {};
    xerces_281 = self.callPackage ./2a-jaxen/xerces_281.nix {};
    xml-apis_10 = self.callPackage ./2a-jaxen/xml-apis_10.nix {};
    xml-apis_130 = self.callPackage ./2a-jaxen/xml-apis_130.nix {};
    xml-apis_202 = self.callPackage ./2a-jaxen/xml-apis_202.nix {};
    xml-resolver = self.callPackage ./2a-jaxen/xml-resolver.nix {};
  });

  maven11DepsScope = lib.makeScope newScope (self: {
    inherit (baseScope) mkJavaPackage;
    inherit (antScope) ant;
    inherit (junitScope) junit4;
    inherit (jaxenScope) dom4j_15 jaxen_11-beta-4 xml-apis_130 xml-resolver;

    bcel_60 = self.callPackage ./2b-maven-deps/bcel_60.nix {};
    cglib_31 = self.callPackage ./2b-maven-deps/cglib_31.nix {};
    classworlds = self.callPackage ./2b-maven-deps/classworlds.nix {};
    commons-beanutils_16 = self.callPackage ./2b-maven-deps/commons-beanutils_16.nix {};
    commons-cli_10 = self.callPackage ./2b-maven-deps/commons-cli_10.nix {};
    commons-collections_21 = self.callPackage ./2b-maven-deps/commons-collections_21.nix {};
    commons-discovery_02 = self.callPackage ./2b-maven-deps/commons-discovery_02.nix {};
    commons-io_24 = self.callPackage ./2b-maven-deps/commons-io_24.nix {};
    commons-jelly = self.callPackage ./2b-maven-deps/commons-jelly.nix {};
    commons-jexl = self.callPackage ./2b-maven-deps/commons-jexl.nix {};
    commons-lang_10 = self.callPackage ./2b-maven-deps/commons-lang_10.nix {};
    commons-lang_20 = self.callPackage ./2b-maven-deps/commons-lang_20.nix {};
    commons-lang_34 = self.callPackage ./2b-maven-deps/commons-lang_34.nix {};
    commons-logging = self.callPackage ./2b-maven-deps/commons-logging.nix {};
    dexmaker = self.callPackage ./2b-maven-deps/dexmaker.nix {};
    dexmaker-dx = self.callPackage ./2b-maven-deps/dexmaker-dx.nix {};
    easymock_33 = self.callPackage ./2b-maven-deps/easymock_33.nix {};
    hamcrest-all = self.callPackage ./2b-maven-deps/hamcrest-all.nix {};
    javax-el_1 = self.callPackage ./2b-maven-deps/javax-el_1.nix {};
    javax-jms_2 = self.callPackage ./2b-maven-deps/javax-jms_2.nix {};
    javax-jsp-api_21 = self.callPackage ./2b-maven-deps/javax-jsp-api_21.nix {};
    javax-mail_14 = self.callPackage ./2b-maven-deps/javax-mail_14.nix {};
    jstl_10 = self.callPackage ./2b-maven-deps/jstl_10.nix {};
    log4j_12 = self.callPackage ./2b-maven-deps/log4j_12.nix {};
    objenesis_21 = self.callPackage ./2b-maven-deps/objenesis_21.nix {};
    plexus-utils = self.callPackage ./2b-maven-deps/plexus-utils.nix {};
    qdox_1 = self.callPackage ./2b-maven-deps/qdox_1.nix {};
    servlet-api_2 = self.callPackage ./2b-maven-deps/servlet-api_2.nix {};
    taglibs-spec_12 = self.callPackage ./2b-maven-deps/taglibs-spec_12.nix {};
    taglibs-impl_12 = self.callPackage ./2b-maven-deps/taglibs-impl_12.nix {};
    xalan = self.callPackage ./2b-maven-deps/xalan.nix {};
    xalan-serlializer_272 = self.callPackage ./2b-maven-deps/xalan-serlializer_272.nix {};
    # = self.callPackage ./2b-maven-deps/ {};
  });

  maven11Scope = lib.makeScope newScope (self: {
    inherit (baseScope) mkJavaPackage;
    inherit (antScope) ant;
    inherit (jaxenScope) jaxen_11-beta-9;
    inherit (maven11DepsScope) commons-cli_10 commons-logging log4j_12 plexus-utils;

    maven_11 = self.callPackage ./2z-maven_11/maven_11.nix {};
  });

  maven20Scope = lib.makeScope newScope (self: {
    inherit (baseScope) mkJavaPackage hamcrestCore;
    inherit (junitScope) junit4;
    inherit (antScope) ant;

    doxia_10 = self.callPackage ./3-maven_20/doxia_10.nix {};
    maven_20 = self.callPackage ./3-maven_20/maven_20.nix {};
  });

  maven22Scope = lib.makeScope newScope (self: {
    inherit stdenv fetchFromGitHub;
    inherit (antScope) ant;

    maven_20 = self.callPackage ./3-maven_22/maven_20.nix {};
    maven_22 = self.callPackage ./3-maven_22/maven_22.nix {};
    commons-cli_12 = self.callPackage ./3-maven_22/commons-cli_12.nix {};
  });

  maven38Scope = lib.makeScope newScope (self: {
    inherit stdenv fetchFromGitHub;
    inherit (baseScope) mkJavaPackage hamcrestCore;
    inherit (junitScope) junit4;
    inherit (antScope) ant;

    modello = self.callPackage ./3-maven_38/modello.nix {};

    # plexusUtils = self.callPackage ./maven-core/plexus-utils.nix {};
    # plexusClassworlds = self.callPackage ./maven-core/plexus-classworlds.nix {};
    # plexusContainers = self.callPackage ./maven-core/plexus-containers.nix {};
    # modelloMinimal = self.callPackage ./maven-core/modello-minimal.nix {};
    # sisu = self.callPackage ./maven-core/sisu.nix {};
    # mavenResolver = self.callPackage ./maven-core/maven-resolver.nix {};
    # mavenWagon = self.callPackage ./maven-core/maven-wagon.nix {};
    #
    # mavenSeed = self.callPackage ./maven-core/maven-seed.nix {};
  });

  maven39Scope = lib.makeScope newScope (self: {
    maven_39 = self.callPackage ./maven_39/maven_39.nix {};
  });
  #
  # Graveyard
in {
  inherit (baseScope) mkJavaPackage;
  inherit baseScope junitScope antScope jaxenScope maven11DepsScope maven11Scope maven20Scope maven22Scope maven38Scope maven39Scope;

  inherit (antScope) ant junit3;
  inherit (maven22Scope) maven_20 maven_22;
  maven = maven39Scope.maven_39;
}
