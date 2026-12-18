{
  lib,
  buildNpmPackage,
  fetchFromGitHub,
}:

buildNpmPackage (finalAttrs: {
  pname = "pi-subagents";
  version = "0.90.0";

  src = fetchFromGitHub {
    owner = "nicobailon";
    repo = "pi-subagents";
    tag = "v${finalAttrs.version}";
    hash = "sha256-I8vK89gZ2o6nTL3N0vvE2/BHJVGJMS4m/VspBlsGYvE=";
  };

  npmDepsHash = "sha256-qtYTJJ+BN715N9tzLOOPyAM5wymO0jfbVPi0HtRNkZo=";
  npmBuildScript = "build:pkg";

  # The source package is private; the publishable package is what build:pkg writes to dist-pkg.
  installPhase = /* bash */ ''
    runHook preInstall

    npm prune --omit=dev --no-save
    cp --recursive dist-pkg "$out"
    cp --recursive node_modules "$out/node_modules"

    runHook postInstall
  '';

  meta = {
    description = "Pi extension for delegating work to child Pi sessions";
    homepage = "https://github.com/nicobailon/pi-subagents";
    license = lib.licenses.mit;
  };
})
