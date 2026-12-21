#!/usr/bin/env bash
# Build the on-device stem-separation engine (demucs-android) and its C wrapper.
#
# Usage: scripts/build-stems-engine.sh <android|host|all> [--model]
#
#   android  builds crates/app/libs/arm64-v8a/libsdengine.so with the NDK for the APK
#   host     builds target/stems-engine/host/libsdengine.so for desktop tests
#   --model  also downloads the pinned htdemucs_6s weights into target/stems-engine/models
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ENGINE_URL="https://github.com/jPaauwe/demucs-android.git"
ENGINE_COMMIT="f4bc42b6c209beea2aa4a04d37c75cd06b0c90d2"
MODEL_URL="https://huggingface.co/adefossez/HTDemucs-6s/resolve/3c5ee475be622df764938de97e4281a7b07ffa58/5c90dfd2.safetensors"
MODEL_SHA256="d2a1745f0744721f6b8ca5bf469b67c651ea5ed1b52998cab033b2158609d411"
VULKAN_TAG="v1.3.296"
SHERPA_TAG="v2.0.4"
SHERPA_ANDROID_URL="https://github.com/k2-fsa/sherpa-onnx/releases/download/$SHERPA_TAG/sherpa-onnx-$SHERPA_TAG-android.tar.bz2"
SHERPA_LINUX_URL="https://github.com/k2-fsa/sherpa-onnx/releases/download/$SHERPA_TAG/sherpa-onnx-$SHERPA_TAG-linux-x64-shared-lib.tar.bz2"
WORK="$ROOT/target/stems-engine"
SRC="$WORK/src"
NATIVE="$ROOT/crates/app/native"

TARGET="${1:-all}"
FETCH_MODEL=0
for arg in "$@"; do
  if [ "$arg" = "--model" ]; then FETCH_MODEL=1; fi
done
case "$TARGET" in
  android|host|all) ;;
  *) echo "usage: $0 <android|host|all> [--model]" >&2; exit 2 ;;
esac

mkdir -p "$WORK"

if [ ! -f "$SRC/src/engine.hpp" ]; then
  echo "Fetching demucs-android $ENGINE_COMMIT"
  rm -rf "$SRC"
  git clone --quiet "$ENGINE_URL" "$SRC"
  git -C "$SRC" checkout --quiet "$ENGINE_COMMIT"
  git -C "$SRC" submodule update --init --quiet
fi

PATCH="$NATIVE/stems-engine.patch"
if [ -f "$PATCH" ] && ! git -C "$SRC" apply --reverse --check "$PATCH" >/dev/null 2>&1; then
  echo "Applying stem engine patch"
  git -C "$SRC" apply "$PATCH"
fi

if [ "$FETCH_MODEL" = 1 ]; then
  MODEL_DIR="$WORK/models"
  MODEL="$MODEL_DIR/htdemucs_6s.safetensors"
  mkdir -p "$MODEL_DIR"
  if [ ! -f "$MODEL" ] || [ "$(sha256sum "$MODEL" | cut -d' ' -f1)" != "$MODEL_SHA256" ]; then
    echo "Downloading htdemucs_6s weights"
    curl -fsSL -o "$MODEL.part" "$MODEL_URL"
    if [ "$(sha256sum "$MODEL.part" | cut -d' ' -f1)" != "$MODEL_SHA256" ]; then
      rm -f "$MODEL.part"
      echo "Model hash mismatch" >&2
      exit 1
    fi
    mv "$MODEL.part" "$MODEL"
  fi
fi

fetch_karaoke_android_libs() {
  local out="$ROOT/crates/app/libs/arm64-v8a"
  if [ -f "$out/libsherpa-onnx-c-api.so" ] && [ -f "$out/libonnxruntime.so" ]; then
    return
  fi
  echo "Fetching sherpa-onnx Android libs $SHERPA_TAG"
  rm -rf "$WORK/sherpa-android"
  mkdir -p "$WORK/sherpa-android" "$out"
  curl -fsSL "$SHERPA_ANDROID_URL" \
    | tar -xj -C "$WORK/sherpa-android" --wildcards \
      './jniLibs/arm64-v8a/libsherpa-onnx-c-api.so' \
      './jniLibs/arm64-v8a/libonnxruntime.so'
  cp "$WORK/sherpa-android/jniLibs/arm64-v8a/libsherpa-onnx-c-api.so" "$out/"
  cp "$WORK/sherpa-android/jniLibs/arm64-v8a/libonnxruntime.so" "$out/"
}

fetch_karaoke_host_libs() {
  local out="$WORK/host"
  if [ -f "$out/libsherpa-onnx-c-api.so" ] && [ -f "$out/libonnxruntime.so" ]; then
    return
  fi
  echo "Fetching sherpa-onnx Linux libs $SHERPA_TAG"
  rm -rf "$WORK/sherpa-linux"
  mkdir -p "$WORK/sherpa-linux" "$out"
  curl -fsSL "$SHERPA_LINUX_URL" \
    | tar -xj -C "$WORK/sherpa-linux" --strip-components=2 \
      "sherpa-onnx-$SHERPA_TAG-linux-x64-shared-lib/lib/libsherpa-onnx-c-api.so" \
      "sherpa-onnx-$SHERPA_TAG-linux-x64-shared-lib/lib/libonnxruntime.so"
  cp "$WORK/sherpa-linux/libsherpa-onnx-c-api.so" "$out/"
  cp "$WORK/sherpa-linux/libonnxruntime.so" "$out/"
}

build_host() {
  fetch_karaoke_host_libs
  VULKAN_DIR="$WORK/vulkan-headers"
  if [ ! -f "$VULKAN_DIR/include/vulkan/vulkan.h" ]; then
    echo "Fetching Vulkan headers $VULKAN_TAG"
    rm -rf "$VULKAN_DIR"
    mkdir -p "$VULKAN_DIR"
    curl -fsSL "https://github.com/KhronosGroup/Vulkan-Headers/archive/refs/tags/$VULKAN_TAG.tar.gz" \
      | tar -xz -C "$VULKAN_DIR" --strip-components=1
  fi
  echo "Building host libsdengine.so"
  cmake -S "$NATIVE" -B "$WORK/build-host" -G Ninja \
    -DCMAKE_BUILD_TYPE=Release \
    -DENGINE_DIR="$SRC" \
    -DVULKAN_HEADERS="$VULKAN_DIR/include"
  cmake --build "$WORK/build-host" -j"$(nproc)"
  mkdir -p "$WORK/host"
  cp "$WORK/build-host/libsdengine.so" "$WORK/host/libsdengine.so"
  strip --strip-unneeded "$WORK/host/libsdengine.so" || true
}

build_android() {
  fetch_karaoke_android_libs
  NDK="${ANDROID_NDK_ROOT:-$HOME/tools/android/ndk/29.0.14206865}"
  if [ ! -f "$NDK/build/cmake/android.toolchain.cmake" ]; then
    echo "Android NDK not found at $NDK (set ANDROID_NDK_ROOT)" >&2
    exit 1
  fi
  echo "Building arm64-v8a libsdengine.so"
  cmake -S "$NATIVE" -B "$WORK/build-android" -G Ninja \
    -DCMAKE_TOOLCHAIN_FILE="$NDK/build/cmake/android.toolchain.cmake" \
    -DANDROID_ABI=arm64-v8a \
    -DANDROID_PLATFORM=android-29 \
    -DCMAKE_BUILD_TYPE=Release \
    -DENGINE_DIR="$SRC"
  cmake --build "$WORK/build-android" -j"$(nproc)"
  mkdir -p "$ROOT/crates/app/libs/arm64-v8a" "$ROOT/crates/app/libs/armeabi-v7a"
  cp "$WORK/build-android/libsdengine.so" "$ROOT/crates/app/libs/arm64-v8a/libsdengine.so"
  # Keep the APK small: debug info is most of the unstripped library.
  "$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-strip" --strip-unneeded \
    "$ROOT/crates/app/libs/arm64-v8a/libsdengine.so"
}

case "$TARGET" in
  host) build_host ;;
  android) build_android ;;
  all) build_host; build_android ;;
esac
echo "Done"
