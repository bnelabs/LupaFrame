#!/bin/sh
set -eu

if [ "$#" -ne 1 ]; then
    printf '%s\n' 'Usage: sh tools/build-scan-runtime.sh NEW_RUNTIME_DIRECTORY' >&2
    exit 1
fi
if [ "$(uname -s)" != Darwin ] || [ "$(uname -m)" != arm64 ] ||
    [ "$(sw_vers -productVersion | cut -d. -f1)" -lt 14 ]; then
    printf '%s\n' 'The scan runtime uses Apple silicon wheels for macOS 14 or later.' >&2
    exit 1
fi

tools=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
case "$1" in
    /*) destination=$1 ;;
    *) destination="$PWD/$1" ;;
esac
if [ -e "$destination" ] || [ -L "$destination" ]; then
    printf '%s\n' 'Choose a new runtime directory.' >&2
    exit 1
fi
parent=$(dirname -- "$destination")
mkdir -p "$parent"
scratch=$(mktemp -d "$parent/.lupaframe-python.XXXXXXXX")
trap 'rm -R -- "$scratch"' EXIT
trap 'exit 1' HUP INT TERM

release=https://github.com/astral-sh/python-build-standalone/releases/download/20261201
archive=cpython-3.13.18%2B20261201-aarch64-apple-darwin-install_only_stripped.tar.gz
checksum=268742d897c489ab565f7d6d00079ddf27cf5960abae4901dfb9abe51a774474
curl --fail --location --silent --show-error --retry 2 --max-time 120 \
    --proto '=https' --proto-redir '=https' "$release/$archive" -o "$scratch/python.tar.gz"
printf '%s  %s\n' "$checksum" "$scratch/python.tar.gz" | shasum -a 256 -c -
tar -xzf "$scratch/python.tar.gz" -C "$scratch"

python="$scratch/python/bin/python3"
PIP_CONFIG_FILE=/dev/null "$python" -I -B -m pip --isolated --disable-pip-version-check install \
    --no-cache-dir --no-compile --only-binary=:all: --require-hashes \
    --index-url https://pypi.org/simple -r "$tools/scan-runtime-requirements.txt"
"$python" -I -B -m pip check
"$python" -I -B -c 'import gdcm, nibabel, nrrd, pydicom; from skimage.measure import marching_cubes'
"$python" -I -B -c '
import os
import sys

source, destination = sys.argv[1:]
if os.path.lexists(destination):
    sys.exit("Choose a new runtime directory.")
os.rename(source, destination)
' "$scratch/python" "$destination"
printf '%s\n' "$destination"
