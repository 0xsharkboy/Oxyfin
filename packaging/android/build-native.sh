#!/usr/bin/env bash
# Builds the native library of the app for each architecture given (arm64, x86_64) and puts it,
# with libmpv and FFmpeg, where Gradle packages it from. Run build-libmpv.sh first.
# Usage: build-native.sh ARCH...   (inside `nix develop .#android`)
# JOBS sets how many compilers run at once (4 by default).
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
: "${ANDROID_HOME:?set ANDROID_HOME to the Android SDK}"
ndk=${ANDROID_NDK_HOME:?set ANDROID_NDK_HOME to NDK r30}
[ $# -gt 0 ] || { sed -n '2,5p' "${BASH_SOURCE[0]}" | sed 's/^# //' >&2; exit 1; }
# Slint compiles its Java helper against these.
export ANDROID_JAR=$ANDROID_HOME/platforms/android-37.0/android.jar
export ANDROID_BUILD_TOOLS_VERSION=36.0.0
export CARGO_BUILD_JOBS=${JOBS:-4}
# Full LTO takes too long to repeat, and an unoptimized build is too slow to judge.
export CARGO_PROFILE_RELEASE_LTO=off
toolchain=$(echo "$ndk"/toolchains/llvm/prebuilt/*)
bin=$toolchain/bin
cd "$here/../.."

for arch in "$@"; do
  case $arch in
    arm64) target=aarch64-linux-android abi=arm64-v8a ;;
    x86_64) target=x86_64-linux-android abi=x86_64 ;;
    *) echo "unknown architecture: $arch" >&2; exit 1 ;;
  esac
  libmpv=$here/build/libmpv/mpv-android/buildscripts/prefix/$arch/lib
  [ -f "$libmpv/libmpv.so" ] || { echo "libmpv is not built for $arch: run build-libmpv.sh $arch" >&2; exit 1; }
  under=${target//-/_}
  export "CC_$under=$bin/${target}26-clang" "CXX_$under=$bin/${target}26-clang++" "AR_$under=$bin/llvm-ar"
  export "CARGO_TARGET_${under^^}_LINKER=$bin/${target}26-clang"
  export "CARGO_TARGET_${under^^}_RUSTFLAGS=-L native=$libmpv -C link-arg=-Wl,-z,max-page-size=16384"
  cargo build --release -p oxyfin-android --target "$target"

  out=$here/app/src/main/jniLibs/$abi
  rm -rf "$out"
  mkdir -p "$out"
  cp "${CARGO_TARGET_DIR:-target}/$target/release/liboxyfin_android.so" "$out/"
  find "$libmpv" -maxdepth 1 -name '*.so' -exec cp -L {} "$out/" \;
  cp "$toolchain/sysroot/usr/lib/$target/libc++_shared.so" "$out/"
  "$bin/llvm-strip" --strip-unneeded "$out"/*.so
  ls -lh "$out"
done
