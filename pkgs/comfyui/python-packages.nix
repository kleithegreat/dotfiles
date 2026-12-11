# torch on the CUDA 13 `-bin` wheels (docs/nix.md), plus wheel-only dependencies nixpkgs lacks.
{ lib, cudaPackages }:

final: prev:

let
  # PyPI's legacy path redirects to the hashed one; `tag` is python-abi-platform.
  fetchWheel =
    {
      pname,
      version,
      hash,
      tag ? "py3-none-any",
      ...
    }@args:
    final.buildPythonPackage (
      {
        pythonImportsCheck = [ pname ];
      }
      // (removeAttrs args [
        "hash"
        "tag"
      ])
      // {
        format = "wheel";
        src = prev.pkgs.fetchurl {
          url = "https://files.pythonhosted.org/packages/${tag |> lib.strings.splitString "-" |> lib.lists.head}/${lib.strings.substring 0 1 pname}/${pname}/${pname}-${version}-${tag}.whl";
          inherit hash;
        };
      }
    );

  fetchNativeWheel =
    {
      nativeBuildInputs ? [ ],
      meta ? { },
      ...
    }@args:
    fetchWheel (
      args
      // {
        nativeBuildInputs =
          (with prev.pkgs; [
            autoPatchelfHook
            autoAddDriverRunpath
          ])
          ++ nativeBuildInputs;
        meta = meta // {
          sourceProvenance = [ lib.sourceTypes.binaryNativeCode ];
        };
      }
    );

  templatesMeta = {
    description = "Example workflow templates bundled with ComfyUI";
    homepage = "https://github.com/Comfy-Org/workflow_templates";
    license = lib.licenses.gpl3Only;
  };
  workflowTemplates =
    suffix: version: hash:
    fetchWheel {
      pname = "comfyui_workflow_templates_${suffix}";
      inherit version hash;
      pythonImportsCheck = [ ];
      meta = templatesMeta;
    };
in
{
  cuda-bindings = prev.cuda-bindings.override { inherit cudaPackages; };

  # The setuptools<82 cap guards only `torch.utils.cpp_extension`, unused here.
  torch-bin = (prev.torch-bin.override { inherit cudaPackages; }).overridePythonAttrs (
    old: {
      pythonRelaxDeps = (old.pythonRelaxDeps or [ ]) ++ [ "setuptools" ];
    }
  );
  torchvision-bin = prev.torchvision-bin.override { inherit cudaPackages; };

  torch = final.torch-bin;
  torchvision = final.torchvision-bin;

  comfyui-frontend-package = fetchWheel {
    pname = "comfyui_frontend_package";
    version = "1.61.13";
    hash = "sha256-ib/yWB1LczKmS2K70ykn5Kntm4EvhWJ9jjb6JrU+QNM=";
    meta = {
      description = "Prebuilt ComfyUI web frontend";
      homepage = "https://github.com/Comfy-Org/ComfyUI_frontend";
      license = lib.licenses.gpl3Only;
    };
  };

  # A partial set of the metapackage's parts leaves the template browser empty.
  comfyui-workflow-templates-core = workflowTemplates "core" "0.3.420" "sha256-wtNcT6HHRdohmQRfAyRE/3LLJ6a/m2zjOWE6aLlYKmg=";
  comfyui-workflow-templates-json = workflowTemplates "json" "0.1.155" "sha256-tR053jNVjOHr+fIJNko/tHbsCysO85PUrxs04Kwo5tg=";
  comfyui-workflow-templates-media-api = workflowTemplates "media_api" "0.3.84" "sha256-wtalmZrDnk839HriMcklV97+Wt2yzGq1wRQQtNWikQo=";
  comfyui-workflow-templates-media-video = workflowTemplates "media_video" "0.3.101" "sha256-YnD9YcjDkxtvADGrrH1MkM7WJN5seRi/+FuJ5sPXSTw=";
  comfyui-workflow-templates-media-image = workflowTemplates "media_image" "0.3.160" "sha256-1KXFVBxwiPatscfaQfXXwcFKA37aamHNi0t2wlH6qpM=";
  comfyui-workflow-templates-media-other = workflowTemplates "media_other" "0.3.229" "sha256-zj2Y+p2EuRTDNf5cm8kDz+++GTKxvDy2uu9/NxtL1DU=";
  comfyui-workflow-templates-media-assets-01 = workflowTemplates "media_assets_01" "0.1.48" "sha256-dzPtEoZ+lea4s5viC8xzV5wo6X5aRAhv+5d8wsHHjEM=";
  comfyui-workflow-templates-media-assets-02 = workflowTemplates "media_assets_02" "0.1.36" "sha256-LdrN124q3sNcClw7SqAJ6Ce9aJKy8+imHSjiqYdPCMg=";
  comfyui-workflow-templates-media-assets-03 = workflowTemplates "media_assets_03" "0.1.12" "sha256-R73LsrJgn1qm7laoP+suT+wJG15W3z9hxVD1HAcst/M=";

  comfyui-workflow-templates = fetchWheel {
    pname = "comfyui_workflow_templates";
    version = "0.11.130";
    hash = "sha256-tIBNzGFhNIle/6pa2c48Kxy8RWzntHm5Bksvj9l7xk8=";
    dependencies = with final; [
      comfyui-workflow-templates-core
      comfyui-workflow-templates-json
      comfyui-workflow-templates-media-api
      comfyui-workflow-templates-media-assets-01
      comfyui-workflow-templates-media-assets-02
      comfyui-workflow-templates-media-assets-03
      comfyui-workflow-templates-media-image
      comfyui-workflow-templates-media-other
      comfyui-workflow-templates-media-video
    ];
    meta = templatesMeta;
  };

  comfyui-embedded-docs = fetchWheel {
    pname = "comfyui_embedded_docs";
    version = "0.5.19";
    hash = "sha256-4NUdvmedVtEhgXHoGXdqq+0CQqlM/bLYakCFhAf/P3Q=";
    meta = {
      description = "Per-node documentation served by the ComfyUI frontend";
      homepage = "https://github.com/Comfy-Org/embedded-docs";
      license = lib.licenses.gpl3Only;
    };
  };

  spandrel = fetchWheel {
    pname = "spandrel";
    version = "0.4.2";
    hash = "sha256-bJPj7L6w5Uj9LfRaYFRys0wWFCh8VrUbszze965SNbU=";
    dependencies = with final; [
      einops
      numpy
      safetensors
      torch
      torchvision
      typing-extensions
    ];
    meta = {
      description = "Single-model-per-architecture loader for PyTorch super-resolution models";
      homepage = "https://github.com/chaiNNer-org/spandrel";
      license = lib.licenses.mit;
    };
  };

  # Required by main.py; its .so files dlopen the GPU driver rather than linking it.
  comfy-aimdo = fetchNativeWheel {
    pname = "comfy_aimdo";
    version = "0.6.2";
    tag = "cp39-abi3-manylinux2014_x86_64.manylinux_2_17_x86_64";
    hash = "sha256-V6VrM0wmn5yq2hYxfUZGVLlh+PCz1eMhbDAEH4JNiCk=";
    dependencies = [ final.torch ];
    meta = {
      description = "AI Model Dynamic Offloader for ComfyUI";
      homepage = "https://github.com/Comfy-Org/comfy-aimdo";
      license = lib.licenses.gpl3Only;
    };
  };

  # Optional: ComfyUI degrades to "no fp8/fp4 support" without it.
  comfy-kitchen = fetchNativeWheel {
    pname = "comfy_kitchen";
    version = "0.2.43";
    tag = "cp312-abi3-manylinux_2_27_x86_64.manylinux_2_28_x86_64";
    hash = "sha256-NfGnriUX9Hfh+BpKVrhqWYqbdD45zZyv4icQ2w90kx0=";
    buildInputs = [ prev.pkgs.stdenv.cc.cc.lib ];
    # Only the selected backend's object loads, so ROCm's may stay unresolved.
    autoPatchelfIgnoreMissingDeps = [ "libamdhip64.so.7" ];
    dependencies = [ final.torch ];
    meta = {
      description = "Fast kernel library for ComfyUI with multiple compute backends";
      homepage = "https://github.com/Comfy-Org/comfy-kitchen";
      license = lib.licenses.asl20;
    };
  };

  # Optional: ComfyUI skips the GLSL nodes if this import fails.
  comfy-angle = fetchNativeWheel {
    pname = "comfy_angle";
    version = "0.1.1";
    tag = "py3-none-manylinux_2_28_x86_64";
    hash = "sha256-PS/KuThuu7VlPWZpb6i8rTKcHRhS6kth8obqmUhahAo=";
    buildInputs = with prev.pkgs; [
      libglvnd
      stdenv.cc.cc.lib
    ];
    meta = {
      description = "Redistributable ANGLE libraries";
      homepage = "https://github.com/Comfy-Org/comfy-angle";
      license = lib.licenses.bsd3;
    };
  };
}
