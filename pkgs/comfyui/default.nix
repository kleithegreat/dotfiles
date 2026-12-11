# nixpkgs' ComfyUI on torch's CUDA `-bin` wheels (docs/nix.md), ahead of the nixpkgs release.
{
  lib,
  fetchFromGitHub,
  python3,
  upstreamComfyui,
}:

let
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

      comfy-aimdo = bump "0.6.2" "sha256-Kf8dPra8N7TxTdZpwgcvEVWOnjFIFMJ3Ol2pusH3PZM=" pyPrev.comfy-aimdo;
      # Its kernels build only under cudaSupport; without them ComfyUI has no fp8/fp4.
      comfy-kitchen = bump "0.2.43" "sha256-sh4JxtnsqOhFd98cBQAXvhCuqLhBdBKQxoZOwm3NheY=" (
        pyPrev.comfy-kitchen.override { cudaSupport = true; }
      );
      comfyui-embedded-docs = bump "0.5.19" "sha256-WUmwBk/BVY/xykRhIZiHZ5oKAthNRpWnhdL5a3+xoRY=" pyPrev.comfyui-embedded-docs;
      comfyui-frontend-package = bump "1.61.13" "sha256-5tvBu0gMq6YRAgXpACago03Dal8WS2PeeqOJTb6uwyE=" pyPrev.comfyui-frontend-package;

      comfyui-workflow-templates =
        (bump "0.11.130" "sha256-s/2PLoK/6p6galESqAoDAVMKNK9/j+7oc5ukYgK4CqY=" pyPrev.comfyui-workflow-templates).overridePythonAttrs
          (old: {
            dependencies = old.dependencies ++ [ pyFinal.comfyui-workflow-templates-media-assets-03 ];
          });
      comfyui-workflow-templates-core = bump "0.3.420" "sha256-FWj3+D08xgx8JKyFms7J0XkGjKk1renVcbRNN+lVS18=" pyPrev.comfyui-workflow-templates-core;
      comfyui-workflow-templates-json = bump "0.1.155" "sha256-N+YAqLSz8Jh7Ka2jIa9CKz6mT2/VI1zHk5z1aX3NaE0=" pyPrev.comfyui-workflow-templates-json;
      comfyui-workflow-templates-media-api = bump "0.3.84" "sha256-a9XEluNo5eQN2H3+JfBm4k1X82AoiLo9+AATqI0GAlk=" pyPrev.comfyui-workflow-templates-media-api;
      comfyui-workflow-templates-media-assets-01 = bump "0.1.48" "sha256-sSxDn1KoVFsKjjIej2LXqogaS9jcnIicO73pexDnEg8=" pyPrev.comfyui-workflow-templates-media-assets-01;
      comfyui-workflow-templates-media-assets-02 = bump "0.1.36" "sha256-b/AYiEv+Bh/+WPFKRjCqMjIAhenIEGUwtPqEJHl6mEw=" pyPrev.comfyui-workflow-templates-media-assets-02;
      comfyui-workflow-templates-media-image = bump "0.3.160" "sha256-iNz3STAsahL1uAPftGcktMiswx0RF87P9RZy2b2F6xg=" pyPrev.comfyui-workflow-templates-media-image;
      comfyui-workflow-templates-media-other = bump "0.3.229" "sha256-bi2wdS8sfOlPaoudRBpfnceLv6dldF8PnqyuzLzmk4U=" pyPrev.comfyui-workflow-templates-media-other;
      comfyui-workflow-templates-media-video = bump "0.3.101" "sha256-dlLtmfubsAs52JBZGdyBUJIB4zXd4jqXNroTiRmQhHY=" pyPrev.comfyui-workflow-templates-media-video;

      comfyui-workflow-templates-media-assets-03 = pyFinal.buildPythonPackage (finalAttrs: {
        pname = "comfyui-workflow-templates-media-assets-03";
        version = "0.1.12";
        pyproject = true;

        src = pyFinal.fetchPypi {
          pname = "comfyui_workflow_templates_media_assets_03";
          inherit (finalAttrs) version;
          hash = "sha256-ElJkWPp2+WGXVZ5qaGGodtjjRjKcdE8kNq5HGFOmtfc=";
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
  version = "0.48.0";
  __intentionallyOverridingVersion = true;
  src = fetchFromGitHub {
    owner = "Comfy-Org";
    repo = "ComfyUI";
    tag = "v${finalAttrs.version}";
    hash = "sha256-MnUjERfIQSEc5zlU0gfiogSoAHT+uWXUeZuRNk+y4GU=";
  };
})
