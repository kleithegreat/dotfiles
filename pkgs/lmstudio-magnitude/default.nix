{
  lib,
  buildNpmPackage,
  esbuild,
  magnitude,
}:

let
  inherit (lib.fileset) toSource unions;
in
buildNpmPackage {
  pname = "lmstudio-magnitude";
  version = "1.0.0";

  src = toSource {
    root = ./.;
    fileset = unions [
      ./manifest.json
      ./install-state.json
      ./package.json
      ./package-lock.json
      ./tsconfig.json
      ./.lmstudio/entry.ts
      ./src
      ./test
    ];
  };

  npmDepsHash = "sha256-5w7jzVVkWnQMqtzxJB9KrB7tzokL69BARlBshaToR+g=";
  nativeBuildInputs = [ esbuild ];
  doCheck = true;

  buildPhase = /* bash */ ''
    runHook preBuild

    esbuild .lmstudio/entry.ts \
      --bundle \
      --platform=node \
      --format=cjs \
      --define:__MAGNITUDE_BIN__='"${lib.getExe magnitude}"' \
      --outfile=.lmstudio/production.js

    runHook postBuild
  '';

  checkPhase = /* bash */ ''
    runHook preCheck

    npm run typecheck
    npm test

    runHook postCheck
  '';

  installPhase = /* bash */ ''
    runHook preInstall

    install -D --mode=0644 manifest.json "$out/manifest.json"
    install -D --mode=0644 install-state.json "$out/install-state.json"
    install -D --mode=0644 package.json "$out/package.json"
    install -D --mode=0644 .lmstudio/production.js "$out/.lmstudio/production.js"

    runHook postInstall
  '';

  meta = {
    description = "LM Studio generator plugin backed by Magnitude";
    license = lib.licenses.asl20;
    platforms = lib.platforms.linux;
  };
}
