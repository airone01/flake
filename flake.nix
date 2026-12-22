{
  description = "r1's Nix configs";

  inputs = {
    deploy-rs = {
      url = "github:serokell/deploy-rs";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    git-hooks = {
      url = "github:cachix/git-hooks.nix";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    nixpkgs.url = "github:nixos/nixpkgs/nixos-unstable";
    nvf = {
      url = "github:notashelf/nvf";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    sops-nix = {
      url = "github:Mic92/sops-nix";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    treefmt-nix = {
      url = "github:numtide/treefmt-nix";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = {
    self,
    nixpkgs,
    ...
  } @ inputs: let
    forAllSystems = nixpkgs.lib.genAttrs [
      "x86_64-linux"
      "aarch64-linux"
    ];

    treefmtEval = forAllSystems (
      system:
        inputs.treefmt-nix.lib.evalModule nixpkgs.legacyPackages.${system} {
          projectRootFile = "flake.nix";
          settings.global.excludes = [
            "**CHANGELOG.md"
            ".release-please-manifest.json"
            "**/*.html"
          ];

          programs = {
            alejandra.enable = true;
            deadnix.enable = true;
            prettier.enable = true;
            rustfmt.enable = true;
            statix.enable = true;
            taplo.enable = true;
          };
        }
    );

    gitHooks = forAllSystems (
      system: let
        pkgs = nixpkgs.legacyPackages.${system};
      in
        inputs.git-hooks.lib.${system}.run {
          src = ./.;
          excludes = [
            ".*CHANGELOG\\.md$"
            "\\.release-please-manifest\\.json$"
            ".*\\.html$"
          ];
          hooks = {
            alejandra.enable = true;
            deadnix.enable = true;
            prettier.enable = true;
            statix.enable = true;
            commitlint = {
              enable = true;
              name = "commitlint";
              entry = "${pkgs.commitlint}/bin/commitlint --edit";
              stages = ["commit-msg"];
            };
          };
        }
    );
  in {
    packages = forAllSystems (
      system: import ./pkgs {inherit inputs system;}
    );

    overlays.default = import ./overlays {inherit inputs;};

    formatter = forAllSystems (
      system: treefmtEval.${system}.config.build.wrapper
    );

    checks = forAllSystems (
      system:
        {
          formatting = treefmtEval.${system}.config.build.check self;
          pre-commit = gitHooks.${system};
        }
        # A VM test; aarch64 builders would need KVM
        // nixpkgs.lib.optionalAttrs (system == "x86_64-linux") {
          lstr-e2e = import ./pkgs/lstr/tests/e2e.nix {
            pkgs = nixpkgs.legacyPackages.${system};
            inherit (self.packages.${system}) lstr;
          };
          mesh = import ./mods/net/mesh/test.nix {
            pkgs = nixpkgs.legacyPackages.${system};
            sopsModule = inputs.sops-nix.nixosModules.sops;
          };
        }
    );

    devShells = forAllSystems (system: let
      pkgs = nixpkgs.legacyPackages.${system};
      overlayedPkgs = pkgs.extend (import ./overlays {inherit inputs;});
    in {
      default = let
        justAliases = pkgs.lib.mapAttrsToList (name: recipe:
          pkgs.writeShellApplication {
            inherit name;
            runtimeInputs = [pkgs.just];
            text = ''exec just ${recipe} "$@"'';
          }) {
          jtb = "boot";
          jtc = "check";
          jts = "switch";
        };
      in
        pkgs.mkShell {
          packages = with pkgs;
            [deploy-rs just lstr nh nix-diff nix-output-monitor]
            ++ justAliases;
          shellHook = gitHooks.${system}.shellHook;
        };

      commitlint = pkgs.mkShell {packages = [pkgs.commitlint];};

      zola = (import ./pkgs/website/devShell.nix) {pkgs = overlayedPkgs;};
    });

    nixosConfigurations = import ./hosts {inherit nixpkgs inputs;};

    deploy.nodes = let
      # I'd rather use nixpkgs's deploy-rs binary than deploy-rs's, I don't want to compile
      deployLib = system:
        (import nixpkgs {
          inherit system;
          overlays = [
            inputs.deploy-rs.overlays.default
            (_: super: {
              deploy-rs = {
                inherit (nixpkgs.legacyPackages.${system}) deploy-rs;
                inherit (super.deploy-rs) lib;
              };
            })
          ];
        }).deploy-rs.lib;

      mkNode = name: {
        hostname,
        sshPort ? null,
        remoteBuild ? true,
      }: let
        cfg = self.nixosConfigurations.${name};
      in {
        inherit hostname remoteBuild;
        sshOpts = nixpkgs.lib.optionals (sshPort != null) ["-p" (toString sshPort)];
        sshUser = "root";
        user = "root";
        profiles.system.path = (deployLib cfg.pkgs.stdenv.hostPlatform.system).activate.nixos cfg;
      };
    in
      builtins.mapAttrs mkNode {
        # over the mesh: Cetus has no fixed public address
        cetus.hostname = (import ./mods/net/mesh/registry.nix).nodes.cetus.ipv4;
        hercules.hostname = "air1.one";
        # The VPS are too small to build their own systems.
        caelum = {
          hostname = "57.129.106.133";
          sshPort = 8261;
          remoteBuild = false;
        };
        crux = {
          hostname = "51.210.214.70";
          sshPort = 8260;
          remoteBuild = false;
        };
      };
  };
}
