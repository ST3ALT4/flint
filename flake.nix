{
  description = "flint dev environment";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  };

  outputs =
    { nixpkgs, ... }:
    let
      supportedSystems = [
        "x86_64-linux"
        "aarch64-linux"
        "x86_64-darwin"
        "aarch64-darwin"
      ];
      forAllSystems = nixpkgs.lib.genAttrs supportedSystems;
    in
    {
      formatter = forAllSystems (system: nixpkgs.legacyPackages.${system}.nixfmt);

      devShells = forAllSystems (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};

          # flint:managed-start
          managedPackages = [
            pkgs.cargo
            pkgs.clippy
            pkgs.rust-analyzer
            pkgs.rustc
            pkgs.rustfmt
          ];
          managedEnv = {
            RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";
          };
          # flint:managed-end

          # Add your own packages here; flint will preserve this list on re-runs.
          userPackages = [ ];
        in
        {
          default = pkgs.mkShell {
            packages = managedPackages ++ userPackages;
            env = managedEnv;
          };
        }
      );
    };
}
