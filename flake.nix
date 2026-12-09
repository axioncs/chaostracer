{
  description = "ChaosTracer - a native daily productivity meter";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      system = "x86_64-linux";
      pkgs = import nixpkgs { inherit system; };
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
    in {
      packages.${system}.default = pkgs.rustPlatform.buildRustPackage {
        pname = "chaostracer";
        version = "0.1.0";
        src = ./.;
        cargoLock.lockFile = ./Cargo.lock;

        nativeBuildInputs = [ pkgs.pkg-config pkgs.makeWrapper ];
        buildInputs = runtimeLibs;

        env.CHAOS_NIX_ASSETS = "${placeholder "out"}/share/chaostracer/assets";

        postInstall = ''
          mkdir -p $out/share/chaostracer/assets $out/share/applications
          mkdir -p $out/share/icons/hicolor/scalable/apps
          cp -r assets/mascot assets/fonts $out/share/chaostracer/assets/
          cp chaostracer.desktop $out/share/applications/
          cp assets/chaostracer.svg $out/share/icons/hicolor/scalable/apps/chaostracer.svg
          wrapProgram $out/bin/chaostracer \
            --set CHAOSTRACER_ASSETS $out/share/chaostracer/assets \
            --prefix LD_LIBRARY_PATH : ${pkgs.lib.makeLibraryPath runtimeLibs}
        '';
      };

      apps.${system}.default = {
        type = "app";
        program = "${self.packages.${system}.default}/bin/chaostracer";
      };

      devShells.${system}.default = pkgs.mkShell {
        inputsFrom = [ self.packages.${system}.default ];
        packages = [ pkgs.rustfmt pkgs.clippy ];
        shellHook = ''
          export LD_LIBRARY_PATH="${pkgs.lib.makeLibraryPath runtimeLibs}:$LD_LIBRARY_PATH"
        '';
      };
    };
}
