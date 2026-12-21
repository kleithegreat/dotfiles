{
  lib,
  buildNpmPackage,
  fetchFromGitHub,
}:

buildNpmPackage (finalAttrs: {
  pname = "pi-subagents";
  version = "0.91.0";

  src = fetchFromGitHub {
    owner = "nicobailon";
    repo = "pi-subagents";
    tag = "v${finalAttrs.version}";
    hash = "sha256-OuqiWwfX6fuO5z1Bfimtv2mIvp8nAeCdeSPVGcCB+UE=";
  };

  npmDepsHash = "sha256-2AYwgVIxZsdepjhjYa1k+B+MShkohgt2fMDRpcRmqtk=";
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
