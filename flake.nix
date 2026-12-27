{
  description = "tracksketch: schematic map illustrations for trip reports";

  inputs.nixpkgs.url = "github:nixos/nixpkgs/nixpkgs-unstable";

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAll = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      packages = forAll (pkgs: {
        default = pkgs.rustPlatform.buildRustPackage {
          pname = "tracksketch";
          version = (pkgs.lib.importTOML ./Cargo.toml).package.version;

          src = pkgs.lib.fileset.toSource {
            root = ./.;
            fileset = pkgs.lib.fileset.unions [
              ./Cargo.toml
              ./Cargo.lock
              ./src
              ./third_party
            ];
          };
          cargoLock.lockFile = ./Cargo.lock;

          nativeBuildInputs = [ pkgs.pkg-config ];
          buildInputs = [ pkgs.maplibre-native ];

          # Link the maplibre_native crate against the installed core
          # (third_party/maplibre_native carries the MLN_SYSTEM patch).
          env.MLN_SYSTEM = 1;

          # MapLibre dlopen()s libvulkan at run time; the core is linked in
          # statically, so the executable's own runpath is the one searched.
          postFixup = ''
            patchelf --add-rpath ${pkgs.lib.makeLibraryPath [ pkgs.vulkan-loader ]} $out/bin/tracksketch
          '';

          meta = {
            description = "Schematic map illustrations of GPX tracks for trip reports";
            license = pkgs.lib.licenses.isc;
            mainProgram = "tracksketch";
            platforms = pkgs.lib.platforms.linux;
          };
        };
      });

      devShells = forAll (pkgs: {
        default = pkgs.mkShell {
          inputsFrom = [ self.packages.${pkgs.stdenv.hostPlatform.system}.default ];
          nativeBuildInputs = with pkgs; [
            clippy
            rustfmt
          ];
          MLN_SYSTEM = 1;
          # The crate builds its C++ bridge with -Werror; fortify warns at -O0.
          hardeningDisable = [ "fortify" ];
          # MapLibre dlopen()s libvulkan at run time.
          LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath [ pkgs.vulkan-loader ];
        };
      });
    };
}
