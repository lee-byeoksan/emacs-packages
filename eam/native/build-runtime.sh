#!/bin/bash
# macOS SDK selection runs inside the cancellable compilation process.
set -eu
cargo=$1
shift
probe_dir=$(mktemp -d "${TMPDIR:-/tmp}/eam-sdk.XXXXXX")
trap 'rm -rf "$probe_dir"' EXIT
trap 'exit 130' INT TERM
clang=$(xcrun --find clang)
default_sdk=$(xcrun --sdk macosx --show-sdk-path)
rustc="$(dirname "$cargo")/rustc"
if [ ! -x "$rustc" ]; then rustc=rustc; fi
printf 'fn main() {}\n' > "$probe_dir/main.rs"
selected=
# Try the requested/default SDK first, then installed siblings.  Resolve
# symlinks to avoid probing aliases of the same SDK repeatedly.
seen='|'
for candidate in "${SDKROOT:-$default_sdk}" "$default_sdk" "$(dirname "$default_sdk")"/MacOSX*.sdk; do
    [ -d "$candidate" ] || continue
    sdk=$(cd "$candidate" && pwd -P)
    case "$seen" in *"|$sdk|"*) continue ;; esac
    seen="$seen$sdk|"
    printf 'EAM: checking Rust linker with SDK %s\n' "$sdk"
    if SDKROOT="$sdk" "$rustc" --crate-name eam_sdk_probe "$probe_dir/main.rs" \
        -C "linker=$clang" -C link-arg=-isysroot -C "link-arg=$sdk" \
        -C "link-arg=-Wl,-syslibroot,$sdk" -o "$probe_dir/probe" \
        > "$probe_dir/check.log" 2>&1; then
        selected=$sdk
        break
    fi
    cat "$probe_dir/check.log"
    # SDK fallback cannot repair unrelated Rust/compiler failures.
    if ! /usr/bin/grep -Eq 'unknown architecture|tapi error|malformed file' "$probe_dir/check.log"; then
        printf 'EAM: toolchain check failed; fix the error above, then run M-x eam-native-build.\n' >&2
        exit 1
    fi
done
if [ -z "$selected" ]; then
    printf 'EAM: no compatible installed macOS SDK; update Command Line Tools, then run M-x eam-native-build.\n' >&2
    exit 1
fi
export SDKROOT="$selected"
# Encoded flags preserve paths containing spaces.  This launcher is used only
# when the user has not supplied Rust flags or an explicit Cargo linker.
sep=$(printf '\037')
export CARGO_ENCODED_RUSTFLAGS="-C${sep}linker=$clang${sep}-C${sep}link-arg=-isysroot${sep}-C${sep}link-arg=$selected${sep}-C${sep}link-arg=-Wl,-syslibroot,$selected"
printf 'EAM: building with SDK %s\n' "$selected"
rm -rf "$probe_dir"
trap - EXIT
exec "$cargo" "$@"
