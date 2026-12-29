#!/bin/bash
# Build on the Emacs machine, including the target .NET runtime.
set -euo pipefail
umask 077
case "$1" in win-x64|win-arm64) ;; *) echo 'Choose win-x64 or win-arm64' >&2; exit 2;; esac
project=$(cd "$(dirname "$0")" && pwd)
archive=$(cd "$(dirname "$2")" && pwd)/$(basename "$2")
stage=$(mktemp -d "${TMPDIR:-/tmp}/eam-windows.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
cp "$project"/*.cs "$project"/EamHost.csproj "$project"/install.ps1 "$stage/"
cd "$stage"
dotnet publish EamHost.csproj --nologo --configuration Release -r "$1" --self-contained true \
  -p:PublishSingleFile=true -p:IncludeNativeLibrariesForSelfExtract=true -o out
cp out/eam-runtime.exe .
zip -q - eam-runtime.exe install.ps1 > "$archive"
