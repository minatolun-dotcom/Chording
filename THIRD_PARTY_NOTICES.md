# Third-party notices

Chording's on-device stem separation uses the following open-source works.

## demucs-android

- Source: https://github.com/jPaauwe/demucs-android (pinned at commit
  `f4bc42b6c209beea2aa4a04d37c75cd06b0c90d2`)
- Licence: MIT. Copyright (c) 2023 Sevag H (demucs.cpp, the basis of
  `src/demucs`) and (c) 2026 Jeroen Paauwe (Android optimisations, GPU backend,
  thread pool, weights reader and the rest).

## demucs.cpp

- Source: https://github.com/sevagh/demucs.cpp
- Licence: MIT. Included inside demucs-android; see its `LICENSE`.

## Demucs and the htdemucs_6s weights

- Source: https://github.com/facebookresearch/demucs
- Weights: https://huggingface.co/adefossez/HTDemucs-6s (Demucs v4.1.0,
  file `5c90dfd2.safetensors`, SHA-256
  `d2a1745f0744721f6b8ca5bf469b67c651ea5ed1b52998cab033b2158609d411`)
- Licence: MIT. Copyright (c) Meta Platforms, Inc. and affiliates.
- Paper: Rouard, Massa and Défossez, "Hybrid Transformers for Music Source
  Separation", ICASSP 2023.

## Spleeter 2-stem weights (Karaoke mode)

- Source: https://github.com/deezer/spleeter and
  https://github.com/k2-fsa/sherpa-onnx (ONNX conversion)
- Weights: https://huggingface.co/csukuangfj/sherpa-onnx-spleeter-2stems-fp16
  (pinned at commit `93ba771920ade509f8cbd6825b1a90856c797e08`)
  - `vocals.fp16.onnx`, SHA-256
    `24cef84aedcd1fe87c0b743ef3370ad34dc1fabf6c9014d6128a75a538c7b668`
  - `accompaniment.fp16.onnx`, SHA-256
    `d14cea55793cc531a5875f5f4da08207d1c5ab9292e8e0099a104eecb014fcc0`
- Licence: MIT (Spleeter, Copyright (c) 2019-present, Deezer SA) and
  Apache-2.0 (sherpa-onnx conversion).
- Used by the optional Karaoke mode; the app downloads the two files once
  and checks their SHA-256 before use.

## sherpa-onnx and ONNX Runtime (Karaoke mode)

- sherpa-onnx: https://github.com/k2-fsa/sherpa-onnx (v2.0.4), Apache-2.0.
  The prebuilt `libsherpa-onnx-c-api.so` for Android is shipped unmodified.
- ONNX Runtime: https://github.com/microsoft/onnxruntime, MIT. The prebuilt
  `libonnxruntime.so` for Android is shipped unmodified.

## Eigen

- Source: https://gitlab.com/libeigen/eigen (used through demucs-android's
  `third_party/eigen` submodule)
- Licence: MPL-2.0. The source is unmodified and is fetched by
  `scripts/build-stems-engine.sh`.

## Khronos Vulkan-Headers (desktop builds only)

- Source: https://github.com/KhronosGroup/Vulkan-Headers
- Licence: Apache-2.0. Headers only; fetched by the build script for the host
  test library.

## cargo-apk2 packaging note

The release APK ships the compiled `libsdengine.so` under `arm64-v8a`. The Rust
`libloading` wrapper calls it at runtime; the engine and weights are not
modified.
