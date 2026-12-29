#!/usr/bin/env python3
"""Build a single-file self-extracting installer. Python is only needed by the builder."""
import argparse
import gzip
import hashlib
from pathlib import Path
import struct
import subprocess

ROOT = Path(__file__).resolve().parents[1]

def platform(data):
    if data[:4] == b'\x7fELF' and data[4:6] == b'\x02\x01':
        machine = struct.unpack_from('<H', data, 18)[0]
        return 'linux', {62: 'x86_64', 183: 'aarch64'}[machine]
    if data[:4] == b'\xcf\xfa\xed\xfe':
        machine = struct.unpack_from('<I', data, 4)[0]
        return 'darwin', {0x1000007: 'x86_64', 0x100000c: 'aarch64'}[machine]
    raise ValueError('Expected a 64-bit Linux ELF or macOS Mach-O runtime; Windows PE is not WSL Linux')

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, help='Prebuilt target runtime; omit to build a native release with Cargo')
    parser.add_argument('--output', type=Path, help='Output .run file (must not already exist)')
    args = parser.parse_args()
    binary = args.binary
    if binary is None:
        # An explicit target directory avoids surprises from CARGO_TARGET_DIR overrides.
        target = ROOT / 'var/host-installer-target'
        subprocess.run(['cargo', 'build', '--release', '--locked', '--manifest-path',
                        str(ROOT / 'native/Cargo.toml'), '--target-dir', str(target)], check=True)
        binary = target / 'release/eam-runtime'
    data = binary.read_bytes()
    if not data or len(data) > 128 * 1024 * 1024:
        parser.error('Runtime must be between 1 byte and 128 MiB')
    try:
        os_name, arch = platform(data)
    except (KeyError, ValueError, IndexError, struct.error) as e:
        parser.error(f'Unsupported runtime format: {e}')
    sha = hashlib.sha256(data).hexdigest()
    output = args.output or ROOT / f'var/installers/eam-host-{os_name}-{arch}-{sha[:12]}.run'
    template = (ROOT / 'scripts/host-installer.sh.in').read_text()
    header = template.replace('@PLATFORM@', f'{os_name}/{arch}').replace('@SHA256@', sha).encode()
    output.parent.mkdir(parents=True, exist_ok=True)
    with output.open('xb') as f:
        f.write(header)
        f.write(gzip.compress(data, compresslevel=9, mtime=0))
    output.chmod(0o700)
    print(output.resolve())

if __name__ == '__main__':
    main()
