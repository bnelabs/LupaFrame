#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
repo=$(pwd)
deps="$repo/target/native-deps"
jobs=${LUPA_BUILD_JOBS:-6}

if [ "$(uname -s)" != Darwin ] || [ "$(uname -m)" != arm64 ]; then
    printf '%s\n' 'The native shell currently targets Apple silicon macOS.' >&2
    exit 1
fi
mkdir -p "$deps"

fetch() {
    url=$1 output=$2 checksum=$3
    if [ -f "$output" ] && printf '%s  %s\n' "$checksum" "$output" | shasum -a 256 -c - >/dev/null 2>&1; then
        return
    fi
    curl --fail --silent --show-error --location --retry 2 "$url" --output "$output.download"
    printf '%s  %s\n' "$checksum" "$output.download" | shasum -a 256 -c -
    mv "$output.download" "$output"
}

if [ ! -f "$deps/filament/include/filament/Engine.h" ]; then
    fetch https://github.com/google/filament/releases/download/v1.81.0/filament-v1.81.0-mac.tgz \
        "$deps/filament-v1.81.0-mac.tgz" dd4dd2db2a27b188e22aac7feb39e1dd06091c5131a42cc581cf8e6d8755cc1c
    mkdir -p "$deps/filament"
    tar xzf "$deps/filament-v1.81.0-mac.tgz" -C "$deps/filament" --strip-components=1
fi

if [ ! -f "$deps/vtk-src/CMakeLists.txt" ]; then
    fetch https://codeload.github.com/Kitware/VTK/tar.gz/refs/tags/v9.6.0 \
        "$deps/vtk-v9.6.0.tar.gz" 28834a06bb03a9a4176ab90922c058e4726710464f4968589a1787a0f09f5f68
    mkdir -p "$deps/vtk-src"
    tar xzf "$deps/vtk-v9.6.0.tar.gz" -C "$deps/vtk-src" --strip-components=1
fi

cmake -S "$deps/vtk-src" -B "$deps/vtk-build" \
    -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF \
    -DVTK_BUILD_TESTING=OFF -DVTK_BUILD_EXAMPLES=OFF -DVTK_ENABLE_WRAPPING=OFF \
    -DVTK_GROUP_ENABLE_StandAlone=DONT_WANT -DVTK_GROUP_ENABLE_Rendering=DONT_WANT \
    -DVTK_GROUP_ENABLE_Imaging=DONT_WANT -DVTK_GROUP_ENABLE_Views=DONT_WANT \
    -DVTK_GROUP_ENABLE_Qt=DONT_WANT -DVTK_GROUP_ENABLE_Web=DONT_WANT -DVTK_GROUP_ENABLE_MPI=DONT_WANT \
    -DVTK_MODULE_ENABLE_VTK_ImagingCore=YES
cmake --build "$deps/vtk-build" --parallel "$jobs"

cargo build --locked --release -p lupa-native
cmake -S "$repo/native" -B "$repo/target/native" -DCMAKE_BUILD_TYPE=Release \
    -DVTK_DIR="$deps/vtk-build" -DFILAMENT_ROOT="$deps/filament" \
    -DLUPA_RUST_LIBRARY="$repo/target/release/liblupa_native.a"
cmake --build "$repo/target/native" --parallel "$jobs"
printf '%s\n' "$repo/target/native/LupaFrame.app"
