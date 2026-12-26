{
  description = "KeyHoarder firmware and configurator development";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    { nixpkgs, rust-overlay, ... }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "aarch64-darwin"
      ];
    in
    {
      devShells = nixpkgs.lib.genAttrs systems (
        system:
        let
          pkgs = import nixpkgs {
            inherit system;
            overlays = [ rust-overlay.overlays.default ];
          };
          rust = pkgs.rust-bin.stable.latest.minimal.override {
            extensions = [
              "clippy"
              "rustfmt"
              "rust-src"
            ];
            targets = [
              "thumbv6m-none-eabi"
              "thumbv7em-none-eabihf"
              "wasm32-unknown-unknown"
            ];
          };
        in
        {
          default = pkgs.mkShell {
            packages = [
              rust
            ]
            ++ (with pkgs; [
              actionlint
              cmake
              clang
              unzip
              zip
              dfu-util
              llvm
              nodejs
              qemu
            ])
            ++ pkgs.lib.optionals pkgs.stdenv.hostPlatform.isLinux [
              pkgs.curl
              pkgs.desktop-file-utils
              pkgs.squashfsTools
            ];
            LIBCLANG_PATH = "${pkgs.llvmPackages.libclang.lib}/lib";
            LD_LIBRARY_PATH = pkgs.lib.optionalString pkgs.stdenv.hostPlatform.isLinux (
              pkgs.lib.makeLibraryPath (
                with pkgs;
                [
                  wayland
                  libxkbcommon
                  libxcb
                  libx11
                  libxcursor
                  libxi
                  vulkan-loader
                  libGL
                ]
              )
            );
          };
        }
      );
    };
}
