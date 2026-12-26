{
  description = "ChaosTracer - a native daily productivity meter";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      system = "x86_64-linux";
      # The mascot art is all rights reserved, so the package is not wholly free.
      # Allow exactly this package, so `nix build` and flake inputs keep working.
      pkgs = import nixpkgs {
        inherit system;
        config.allowUnfreePredicate = p: nixpkgs.lib.getName p == "chaostracer";
      };

      cargoToml = builtins.fromTOML (builtins.readFile ./Cargo.toml);
      version = cargoToml.package.version;

      runtimeLibs = with pkgs; [
        sqlite
        wayland
        libxkbcommon
        libGL
        vulkan-loader
        libx11
        libxcursor
        libxi
        libxrandr
        libxinerama
      ];

      package = pkgs.rustPlatform.buildRustPackage {
        pname = "chaostracer";
        inherit version;
        src = ./.;
        cargoLock.lockFile = ./Cargo.lock;

        nativeBuildInputs = [ pkgs.pkg-config pkgs.makeWrapper ];
        buildInputs = runtimeLibs;

        env.CHAOS_NIX_ASSETS = "${placeholder "out"}/share/chaostracer/assets";

        postInstall = ''
          mkdir -p $out/share/chaostracer/assets $out/share/applications
          mkdir -p $out/share/icons/hicolor/scalable/apps
          mkdir -p $out/share/licenses/chaostracer
          cp -r assets/mascot assets/fonts $out/share/chaostracer/assets/
          cp chaostracer.desktop $out/share/applications/
          cp assets/chaostracer.svg $out/share/icons/hicolor/scalable/apps/chaostracer.svg
          cp LICENSE $out/share/licenses/chaostracer/LICENSE
          cp assets/mascot/LICENSE $out/share/licenses/chaostracer/LICENSE.mascot-art
          wrapProgram $out/bin/chaostracer \
            --set CHAOSTRACER_ASSETS $out/share/chaostracer/assets \
            --prefix LD_LIBRARY_PATH : ${pkgs.lib.makeLibraryPath runtimeLibs}
        '';

        meta = {
          description = "Native desktop productivity meter";
          homepage = "https://github.com/axioncs/chaostracer";
          license = [
            pkgs.lib.licenses.mit # code
            pkgs.lib.licenses.unfree # mascot art: assets/mascot/LICENSE
          ];
          mainProgram = "chaostracer";
        };
      };
    in {
      packages.${system}.default = package;

      checks.${system}.cargo-test = package.overrideAttrs (_: {
        buildPhase = "cargo test --locked --release";
        installPhase = "touch $out";
      });

      apps.${system}.default = {
        type = "app";
        program = "${package}/bin/chaostracer";
      };

      devShells.${system}.default = pkgs.mkShell {
        inputsFrom = [ package ];
        packages = [ pkgs.rustfmt pkgs.clippy ];
        shellHook = ''
          export LD_LIBRARY_PATH="${pkgs.lib.makeLibraryPath runtimeLibs}:$LD_LIBRARY_PATH"
        '';
      };
    };
}
