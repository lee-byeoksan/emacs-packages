#!/usr/bin/env bash
# Sent as the SSH command. stdin is the payload, never shell input.
set -euo pipefail
umask 077
mode=$1
expected=$2
root=$3
bin=$4
case "$(uname -s)" in Linux|Darwin) ;; *) echo 'Use a Linux/WSL2 or macOS host.' >&2; exit 1;; esac
stage=$(mktemp -d "${TMPDIR:-/tmp}/eam-ssh.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
cd "$stage"
cat > payload
digest() {
  if command -v sha256sum >/dev/null; then
    sha256sum "$1" | awk '{print $1}'
  else
    shasum -a 256 "$1" | awk '{print $1}'
  fi
}
[[ "$(digest payload)" == "$expected" ]] || { echo 'Incomplete or corrupt SSH upload.' >&2; exit 1; }
case "$mode" in
  package)
    cd "$HOME"
    bash "$stage/payload" --root "$root" --bin-dir "$bin" ;;
  source)
    export PATH="$HOME/.cargo/bin:$PATH"
    command -v cargo >/dev/null && command -v cc >/dev/null || {
      echo 'Remote build requires Rust/Cargo and a C compiler. Use C-u M-x eam-host-install with a matching .run file.' >&2
      exit 1
    }
    tar -xzf payload
    build=(cargo build --locked --release --target-dir "$stage/target")
    if [[ $(uname -s) == Darwin && -z ${RUSTFLAGS:-} && -z ${CARGO_ENCODED_RUSTFLAGS:-} &&
          -z ${CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER:-} && -z ${CARGO_TARGET_X86_64_APPLE_DARWIN_LINKER:-} ]]; then
      bash build-runtime.sh "${build[@]}"
    else
      "${build[@]}"
    fi
    runtime="$stage/target/release/eam-runtime"
    cd "$HOME"
    "$runtime" host-install install --release "$(digest "$runtime")" --root "$root" --bin-dir "$bin" ;;
  *) exit 2 ;;
esac
