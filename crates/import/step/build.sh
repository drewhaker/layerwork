#!/bin/sh
# Compile against Ubuntu 24.04's dynamically linked OCCT 7.6 libraries.
set -eu
out=${1:-target/debug}
prefix=${OCCT_PREFIX:-/usr}
mkdir -p "$out"
g++ -std=c++17 -O2 -Wall -Wextra -Werror -isystem "$prefix/include/opencascade" \
    -L"$prefix/lib/x86_64-linux-gnu" "$(dirname "$0")/reader.cpp" \
    -lTKSTEP -lTKXSBase -lTKMesh -lTKTopAlgo -lTKBRep -lTKMath -lTKernel \
    -o "$out/layerwork-step"
