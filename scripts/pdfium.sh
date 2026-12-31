#!/usr/bin/env bash
# Puts the PDFium library of this system in target/pdfium/ for the tests of
# the pdf feature (T233, ADR-T233-1). Does nothing when it is there.
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

base="https://github.com/bblanchon/pdfium-binaries/releases/download/"
release="chromium/8244"
case "$(uname -s)" in
    Linux)
        archive="pdfium-linux-x64.tgz"
        sha256="ad5d71bf468039425f6022ddcb1e4e30059dba4f5b72c65a22cd1f9b4d9aff44"
        member="lib/libpdfium.so"
        ;;
    MINGW* | MSYS* | CYGWIN*)
        archive="pdfium-win-x64.tgz"
        sha256="10b05c6add7e0cdc5d675321b794215356c3ec48bff410c673d62a83538b798b"
        member="bin/pdfium.dll"
        ;;
    *)
        echo "pdfium.sh: no PDFium archive for $(uname -s)" >&2
        exit 1
        ;;
esac

library="target/pdfium/${member##*/}"
if [[ -f "$library" ]]; then
    exit 0
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
curl --fail --location --silent --show-error --output "$work/$archive" \
    "$base$release/$archive"
echo "$sha256  $work/$archive" | sha256sum --check --quiet
tar -xzf "$work/$archive" -C "$work" "$member"
mkdir -p target/pdfium
mv "$work/$member" "$library"
