# nixpkgs' ComfyUI on torch's CUDA `-bin` wheels (docs/nix.md), ahead of the nixpkgs release.
{
  lib,
  fetchFromGitHub,
  python3,
  stdenv,
  upstreamComfyui,
}:

let
  inherit (lib.strings) concatMapStringsSep;

  bump =
    version: hash: pkg:
    pkg.overridePythonAttrs (old: {
      inherit version;
      src = old.src.override { inherit hash; };
    });

  python = python3.override {
    self = python;
    packageOverrides = pyFinal: pyPrev: {
      torch = pyFinal.torch-bin;
      torchvision = pyFinal.torchvision-bin;
      triton-bin = pyPrev.triton-bin.overridePythonAttrs (old: {
        dontStrip = false;
        stripDebugList = [ "${python.sitePackages}/triton/_C" ];
        stripDebugFlags = [ "--strip-unneeded" ];
        postFixup = old.postFixup + /* bash */ ''
          cd "$out/${python.sitePackages}"
          substituteInPlace triton-*.dist-info/entry_points.txt \
            --replace-fail "amd = triton.backends.amd" ""
          # Triton uses backends/nvidia/bin/ptxas; the legacy symlink pins all of nvcc.
          rm triton/third_party/cuda/bin/ptxas
          rm --recursive triton/backends/amd
          rm triton/backends/nvidia/lib/cupti/*.a
        '' + lib.optionalString (builtins.all (cap: lib.versionOlder cap "9.0") pyFinal.torch.cudaCapabilities) /* bash */ ''
          rm triton/backends/nvidia/bin/ptxas-blackwell
          rm --recursive triton/backends/nvidia/lib/cupti-blackwell
        '';
      });

      comfy-aimdo = bump "0.6.2" "sha256-Kf8dPra8N7TxTdZpwgcvEVWOnjFIFMJ3Ol2pusH3PZM=" pyPrev.comfy-aimdo;
      # Its kernels build only under cudaSupport; without them ComfyUI has no fp8/fp4.
      # nixpkgs' --config-setting=--cuda-archs is ignored by setuptools, so set COMFY_CUDA_ARCHS to honor cudaCapabilities.
      comfy-kitchen =
        (bump "0.2.44" "sha256-hYEzKKwXtAV9l7L6ZKeTObeW7KMlOpuSBq2xBl3dXAQ=" (
          pyPrev.comfy-kitchen.override { cudaSupport = true; }
        )).overridePythonAttrs
          (old: {
            env = (old.env or { }) // {
              COMFY_CUDA_ARCHS = concatMapStringsSep ";" pyFinal.torch.cudaPackages.flags.dropDots pyFinal.torch.cudaCapabilities;
            };
          });
      comfyui-embedded-docs = bump "0.5.20" "sha256-3AKjgMD2EvOderJI4BROlImm5MTR9AlmdzzGIJxMVQ0=" pyPrev.comfyui-embedded-docs;
      comfyui-frontend-package = bump "1.61.21" "sha256-AdKCZBRCHzvUj6sCaq2xOgoVa5xtgzcmr64wwBttfWk=" pyPrev.comfyui-frontend-package;

      comfyui-workflow-templates =
        (bump "0.11.135" "sha256-Ec7Fu1oNlq7pI7Ed89nZKQqX7C/cNvgvIm5nWsgfxGA=" pyPrev.comfyui-workflow-templates).overridePythonAttrs
          (old: {
            dependencies = old.dependencies ++ [ pyFinal.comfyui-workflow-templates-media-assets-03 ];
          });
      comfyui-workflow-templates-core = bump "0.3.425" "sha256-oQD1w0K6MdTzybM8xL/bFBDMGkIM/KTCA/XJp7kmnlo=" pyPrev.comfyui-workflow-templates-core;
      comfyui-workflow-templates-json = bump "0.1.160" "sha256-KV7/3NYUbPipV6MoF+S7omg2HqYjiceS2+j/PKgcc40=" pyPrev.comfyui-workflow-templates-json;
      comfyui-workflow-templates-media-api = bump "0.3.84" "sha256-a9XEluNo5eQN2H3+JfBm4k1X82AoiLo9+AATqI0GAlk=" pyPrev.comfyui-workflow-templates-media-api;
      comfyui-workflow-templates-media-assets-01 = bump "0.1.48" "sha256-sSxDn1KoVFsKjjIej2LXqogaS9jcnIicO73pexDnEg8=" pyPrev.comfyui-workflow-templates-media-assets-01;
      comfyui-workflow-templates-media-assets-02 = bump "0.1.36" "sha256-b/AYiEv+Bh/+WPFKRjCqMjIAhenIEGUwtPqEJHl6mEw=" pyPrev.comfyui-workflow-templates-media-assets-02;
      comfyui-workflow-templates-media-image = bump "0.3.160" "sha256-iNz3STAsahL1uAPftGcktMiswx0RF87P9RZy2b2F6xg=" pyPrev.comfyui-workflow-templates-media-image;
      comfyui-workflow-templates-media-other = bump "0.3.229" "sha256-bi2wdS8sfOlPaoudRBpfnceLv6dldF8PnqyuzLzmk4U=" pyPrev.comfyui-workflow-templates-media-other;
      comfyui-workflow-templates-media-video = bump "0.3.101" "sha256-dlLtmfubsAs52JBZGdyBUJIB4zXd4jqXNroTiRmQhHY=" pyPrev.comfyui-workflow-templates-media-video;

      comfyui-workflow-templates-media-assets-03 = pyFinal.buildPythonPackage (finalAttrs: {
        pname = "comfyui-workflow-templates-media-assets-03";
        version = "0.1.16";
        pyproject = true;

        src = pyFinal.fetchPypi {
          pname = "comfyui_workflow_templates_media_assets_03";
          inherit (finalAttrs) version;
          hash = "sha256-BAOm+qKCy+MVaRbiXOkmCm2VmvHUGooN01u8QjH1St8=";
        };

        build-system = [ pyFinal.setuptools ];

        doCheck = false;

        pythonImportsCheck = [ "comfyui_workflow_templates_media_assets_03" ];

        meta = {
          description = "Media assets bundle 03 for ComfyUI workflow templates";
          homepage = "https://github.com/Comfy-Org/workflow_templates";
          license = lib.licenses.mit;
        };
      });
    };
  };
in
(upstreamComfyui.override { python3 = python; }).overrideAttrs (finalAttrs: old: {
  version = "0.49.0";
  __intentionallyOverridingVersion = true;
  postInstall = /* bash */ ''
    wrapProgram "$out/bin/comfyui" --suffix PATH : ${lib.makeBinPath [ stdenv.cc ]}
  '';
  src = fetchFromGitHub {
    owner = "Comfy-Org";
    repo = "ComfyUI";
    tag = "v${finalAttrs.version}";
    hash = "sha256-8ew1wqgDIgqUXKUAXRQ5+FZHdwvknhh82QBsMzGhPOM=";
  };
})
