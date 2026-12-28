{
  description = "GUI Hugging Face (Rust + GTK4/libadwaita)";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";
  };

  outputs = { self, nixpkgs }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
    in
    {
      devShells.${system}.default = pkgs.mkShell {
        name = "hf-gui-dev";
        packages = [
          pkgs.rustc
          pkgs.cargo
          pkgs.gcc
          pkgs.pkg-config
          pkgs.gtk4
          pkgs.libadwaita
          pkgs.webkitgtk_6_0
          pkgs.python3Packages.huggingface-hub
        ];
        env = {
          PKG_CONFIG_PATH = "${pkgs.gtk4}/lib/pkgconfig:${pkgs.libadwaita}/lib/pkgconfig:${pkgs.webkitgtk_6_0.dev}/lib/pkgconfig";
          LD_LIBRARY_PATH = "${pkgs.gtk4}/lib:${pkgs.libadwaita}/lib:${pkgs.webkitgtk_6_0}/lib";
        };
      };
    };
}
