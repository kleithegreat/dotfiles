{
  lib,
  stdenv,
  stdenvNoCC,
  fetchFromGitHub,
  fetchurl,
  kernel,
  kernelModuleMakeFlags,
  python3,
  zstd,
}:

let
  # gpu-unlock's own pin, independent of the driver that runs (docs/nvidia.md).
  nvidia = "610.43.03";
in
stdenv.mkDerivation (finalAttrs: {
  pname = "gpu-unlock";
  version = "2.0.0-unstable-2026-10-28";

  src = fetchFromGitHub {
    owner = "Zagitta";
    repo = "gpu-unlock";
    rev = "7eb51bccae0a0b7e599e084d971170e9a1e82d0c";
    hash = "sha256-1KD/J1S1uyI5GGoTwQ1cU/sXeEKlG54exSvi6U+j73M=";
  };

  sourceRoot = "${finalAttrs.src.name}/kernel/gpu_unlock";

  nativeBuildInputs = kernel.moduleBuildDependencies;
  makeFlags = kernelModuleMakeFlags ++ [
    "--directory=${kernel.dev}/lib/modules/${kernel.modDirVersion}/build"
    "M=$(PWD)"
  ];
  buildFlags = [ "modules" ];
  # modules_install, not a plain copy: it runs cmd_sign, whose .ko.cer the module aggregator requires.
  installFlags = [ "INSTALL_MOD_PATH=${placeholder "out"}" ];
  installTargets = [ "modules_install" ];

  passthru.firmware = stdenvNoCC.mkDerivation {
    pname = "gpu-unlock-firmware";
    inherit (finalAttrs) version src;

    moduleSource = fetchurl {
      url = "https://download.nvidia.com/XFree86/NVIDIA-kernel-module-source/NVIDIA-kernel-module-source-${nvidia}.tar.xz";
      hash = "sha256-fhGJI8eiPtw2EU1jJzpG4+BOmvmGlaQiA+esLf6fwdw=";
    };
    installer = fetchurl {
      url = "https://download.nvidia.com/XFree86/Linux-x86_64/${nvidia}/NVIDIA-Linux-x86_64-${nvidia}-no-compat32.run";
      hash = "sha256-4IRFHbcwpt8p09dPZVdJxNI248lF99lLUgXoQxj+L5A=";
    };

    nativeBuildInputs = [ python3 zstd ];

    buildPhase = /* bash */ ''
      runHook preBuild
      tar --extract --file=$moduleSource
      python3 firmware/extract_gsp.py $installer assets
      python3 firmware/extract_boot_assets.py NVIDIA-kernel-module-source-${nvidia} assets
      runHook postBuild
    '';

    installPhase = /* bash */ ''
      runHook preInstall
      install -D --mode=0644 --target-directory=$out/lib/firmware/gpu-unlock/${nvidia} assets/*.bin
      runHook postInstall
    '';

    meta = finalAttrs.meta // {
      description = "Firmware gpu-unlock generates from NVIDIA ${nvidia}";
      license = [ lib.licenses.mit lib.licenses.unfreeRedistributableFirmware ];
      sourceProvenance = [ lib.sourceTypes.binaryFirmware ];
    };
  };

  meta = {
    description = "Lifts the GeForce half-rate cap on FP16/BF16/TF32 tensor math before nvidia loads";
    homepage = "https://github.com/Zagitta/gpu-unlock";
    license = lib.licenses.gpl2Only;
    platforms = [ "x86_64-linux" ];
  };
})
