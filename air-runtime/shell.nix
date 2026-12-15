{ pkgs ? import <nixpkgs> {} }:
pkgs.mkShell {
  nativeBuildInputs = with pkgs; [ rustc cargo rustfmt pkg-config clang cmake jdk21_headless xorg-server ];
  buildInputs = with pkgs; [ openssl alsa-lib udev vulkan-loader libx11 libxcursor libxi libxrandr libxkbcommon wayland fontconfig freetype ];
  packages = with pkgs; [ (python3.withPackages (ps: [ ps.websockets ])) ];
  LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (with pkgs; [ libxkbcommon vulkan-loader wayland libx11 libxcursor libxi libxrandr libGL ]);
}
