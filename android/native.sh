#!/usr/bin/env bash
set -euo pipefail
export ANDROID_NDK_ROOT="$ANDROID_HOME/ndk/27.2.12479018"
export PATH="$ANDROID_NDK_ROOT/toolchains/llvm/prebuilt/linux-x86_64/bin:$PATH"
out="$PWD/android/src/main/jniLibs"
mkdir -p "$out"/{arm64-v8a,x86_64}
work=$(mktemp -d)
cd "$work"
curl -fsSL --retry 3 https://github.com/openssl/openssl/releases/download/openssl-3.5.10/openssl-3.5.10.tar.gz -o openssl.tgz
echo '809c73022dfbda5dc7c6c6908cb838d59cbbace61c02f4e6b5cbf0b3c456ca03  openssl.tgz' | sha256sum -c
tar xf openssl.tgz
build() {
  local cpu=$1 abi=$2 arch=$3 digest=$4
  mkdir "$work/$cpu"
  cd "$work/$cpu"
  curl -fsSL --retry 3 "https://github.com/FallenProjects/tdlib-build/releases/download/v1.8.72/TDLib-tdjson-android-$cpu-static.tar.gz" -o td.tgz
  echo "$digest  td.tgz" | sha256sum -c
  tar xf td.tgz
  ../openssl-3.5.10/Configure "android-$arch" -D__ANDROID_API__=29 no-shared no-tests no-module -fPIC
  make -s -j"$(nproc)" build_libs >build.log
  echo '{ global: td_send; td_execute; td_receive; td_create_client_id; local: *; };' > exports.map
  local so="$out/$abi/libtdjson.so"
  "${cpu}-linux-android29-clang++" -shared -static-libstdc++ -Wl,-soname,libtdjson.so \
    -Wl,-z,defs,-z,max-page-size=16384,--gc-sections,--version-script=exports.map \
    -Wl,--whole-archive libtdjson_static.a -Wl,--no-whole-archive \
    -Wl,--start-group libtd*.a libssl.a libcrypto.a -Wl,--end-group -lz -llog -latomic -ldl -o "$so"
  llvm-strip --strip-unneeded "$so"
  llvm-nm -D "$so" | grep ' T td_create_client_id'
  strings "$so" | grep -F 'OpenSSL 3.5.10 ' | head -c 100
}
build aarch64 arm64-v8a arm64 3a0fe1944393e4ead48eb0ef372c81941d4ab967589c10ec3521e412fe4db593
build x86_64 x86_64 x86_64 8ed6d33b693169701a950ca952b2a818a3c6eb39a7b1171bfd483970a21abe58
