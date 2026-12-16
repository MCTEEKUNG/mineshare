#!/usr/bin/env bash
set -euo pipefail

SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}}"
NDK_VERSION="${NDK_VERSION:-29.0.14206865}"
ABIS=("arm64-v8a")

while [[ $# -gt 0 ]]; do
  case "$1" in
    --abi)
      shift
      IFS=',' read -r -a ABIS <<< "${1:?missing --abi value}"
      ;;
    --sdk)
      shift
      SDK="${1:?missing --sdk value}"
      ;;
    --ndk-version)
      shift
      NDK_VERSION="${1:?missing --ndk-version value}"
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 1
      ;;
  esac
  shift
done

PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
NDK_ROOT="$SDK/ndk/$NDK_VERSION"
HOST_TAG="$(uname -s | tr '[:upper:]' '[:lower:]')-x86_64"
TOOLCHAIN="$NDK_ROOT/toolchains/llvm/prebuilt/$HOST_TAG/bin"

if [[ ! -d "$TOOLCHAIN" ]]; then
  echo "Android NDK toolchain missing at $TOOLCHAIN" >&2
  exit 1
fi

export ANDROID_NDK_HOME="$NDK_ROOT"
export ANDROID_NDK_ROOT="$NDK_ROOT"
export ANDROID_PLATFORM="android-34"
export OPUS_STATIC="1"
export OPUS_NO_PKG="1"
export CMAKE_GENERATOR="${CMAKE_GENERATOR:-Ninja}"
export PATH="$TOOLCHAIN:$PATH"

cd "$PROJECT_ROOT"
mkdir -p "$PROJECT_ROOT/target/android-toolchains"

for arch in "${ABIS[@]}"; do
  cmake_wrapper="$PROJECT_ROOT/target/android-toolchains/$arch.cmake"
  cat > "$cmake_wrapper" <<EOF
set(ANDROID_ABI "$arch" CACHE STRING "Android ABI" FORCE)
set(ANDROID_PLATFORM "android-34" CACHE STRING "Android API" FORCE)
include("$NDK_ROOT/build/cmake/android.toolchain.cmake")
EOF
  export CMAKE_TOOLCHAIN_FILE="$cmake_wrapper"

  case "$arch" in
    arm64-v8a)
      triple="aarch64-linux-android"
      export ANDROID_ABI="arm64-v8a"
      export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$TOOLCHAIN/aarch64-linux-android34-clang"
      export CC_aarch64_linux_android="$TOOLCHAIN/aarch64-linux-android34-clang"
      export CXX_aarch64_linux_android="$TOOLCHAIN/aarch64-linux-android34-clang++"
      export AR_aarch64_linux_android="$TOOLCHAIN/llvm-ar"
      ;;
    x86_64)
      triple="x86_64-linux-android"
      export ANDROID_ABI="x86_64"
      export CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER="$TOOLCHAIN/x86_64-linux-android34-clang"
      export CC_x86_64_linux_android="$TOOLCHAIN/x86_64-linux-android34-clang"
      export CXX_x86_64_linux_android="$TOOLCHAIN/x86_64-linux-android34-clang++"
      export AR_x86_64_linux_android="$TOOLCHAIN/llvm-ar"
      ;;
    *)
      echo "Unsupported Android ABI: $arch" >&2
      exit 1
      ;;
  esac

  rustup target add "$triple"
  cargo build --release --locked -p mineshare-android --target "$triple"
  dest="$PROJECT_ROOT/android/app/src/main/jniLibs/$arch"
  mkdir -p "$dest"
  cp -f "target/$triple/release/libmineshare_android.so" "$dest/libmineshare_android.so"
done
