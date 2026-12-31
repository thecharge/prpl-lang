{
  description = "PRPL - compiled zero-GC systems language toolchain by Radoslav Sandov";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
  };

  outputs = { self, nixpkgs }:
    let
      version = builtins.replaceStrings [ "\n" "\r" " " ] [ "" "" "" ] (builtins.readFile ./VERSION);
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "x86_64-darwin"
        "aarch64-darwin"
      ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      packages = forAllSystems (pkgs: rec {
        prpl = pkgs.rustPlatform.buildRustPackage {
          pname = "prpl";
          inherit version;
          src = self;
          cargoLock.lockFile = ./Cargo.lock;
          buildAndTestSubdir = "crates/prpl-cli";
          doCheck = false;

          nativeBuildInputs = [ pkgs.pkg-config ];
          buildInputs = pkgs.lib.optionals pkgs.stdenv.isLinux [ pkgs.openssl ];

          meta = with pkgs.lib; {
            description = "PRPL by Radoslav Sandov - compiled zero-GC systems language toolchain";
            homepage = "https://sndv.xyz";
            license = licenses.mit;
            mainProgram = "prpl";
            platforms = platforms.unix;
          };
        };
        default = prpl;
      });

      apps = forAllSystems (pkgs: {
        default = {
          type = "app";
          program = "${self.packages.${pkgs.system}.prpl}/bin/prpl";
        };
      });

      devShells = forAllSystems (pkgs: {
        default = pkgs.mkShell {
          packages = [
            pkgs.rustc
            pkgs.cargo
            pkgs.python3
            pkgs.zig
            pkgs.pkg-config
          ];
        };
      });
    };
}
