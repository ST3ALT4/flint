{
  description = "flint dev environment";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-25.05";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs = { self, nixpkgs, flake-utils }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        pkgs = nixpkgs.legacyPackages.${system};

        # flint:managed-start
        managedPackages = with pkgs; [
          rustup
        ];
        # flint:managed-end

        # Add your own packages here; flint will preserve this list on re-runs.
        userPackages = with pkgs; [
        ];
      in
      {
        devShells.default = pkgs.mkShell {
          packages = managedPackages ++ userPackages;
        };
      });
}
