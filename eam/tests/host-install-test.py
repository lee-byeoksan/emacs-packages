#!/usr/bin/env python3
"""Test the single-file installer only in temporary directories, using a fake CLI."""
import gzip
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
BIN = Path(os.environ.get('EAM_NATIVE_BIN', ROOT / 'native/target/debug/eam-runtime'))
FIXTURE = Path(os.environ.get('EAM_NATIVE_FIXTURE', BIN.parent / 'examples/fixture'))

def run(args, payload=None, ok=True):
    p = subprocess.run([str(a) for a in args], input=json.dumps(payload) if payload is not None else None,
                       capture_output=True, text=True, timeout=75)
    assert (p.returncode == 0) == ok, (p.returncode, p.stdout, p.stderr)
    return p

def result(args, payload=None, ok=True):
    return json.loads(run(args, payload, ok).stdout)

with tempfile.TemporaryDirectory(prefix="eam-install 한글 ' ") as temporary:
    temp = Path(temporary)
    package = temp / 'installer.run'
    run(['python3', ROOT / 'scripts/build-host-installer.py', '--binary', BIN, '--output', package])
    prefix, bin_dir, root = temp / 'install', temp / 'bin', temp / 'records'
    runtime = bin_dir / 'eam-runtime'
    options = ['--prefix', prefix, '--bin-dir', bin_dir, '--root', root]
    sessions, session_runtimes = [], []
    def host(action, q=None, ok=True):
        return result([runtime, 'host', action], dict(q or {}, root=str(root)), ok=ok)
    try:
        assert 'No sudo' in run(['bash', package, '--help']).stdout
        data = package.read_bytes()
        header, payload = data.split(b'\n__EAM_PAYLOAD_BELOW__\n', 1)
        bad_arch = temp / 'wrong-arch.run'
        bad_arch.write_bytes(header.replace(b'linux/', b'wrong/').replace(b'darwin/', b'wrong/') + b'\n__EAM_PAYLOAD_BELOW__\n' + payload)
        run(['bash', bad_arch, *options], ok=False)
        assert not prefix.exists()
        corrupt = temp / 'corrupt.run'
        corrupt.write_bytes(header + b'\n__EAM_PAYLOAD_BELOW__\n' + gzip.compress(b'corrupt payload'))
        assert 'checksum mismatch' in run(['bash', corrupt, *options], ok=False).stderr
        assert not prefix.exists()
        bin_dir.mkdir()
        runtime.write_text('unrelated executable')
        run(['bash', package, *options], ok=False)
        assert runtime.read_text() == 'unrelated executable'
        runtime.unlink()
        assert result(['bash', package, *options])['state'] == 'installed'
        assert runtime.is_symlink() and (prefix / 'uninstall.sh').is_file()
        first_release = runtime.resolve()
        assert result([runtime, 'host-daemon', 'status', root])['state'] == 'running'
        assert result(['bash', package, *options])['state'] == 'installed'
        created = host('start', dict(request_id='a'*32, provider='Claude', directory=str(temp),
                                    executable=str(FIXTURE), telemetry=False))['result']
        sessions.append(created['session'])
        session_runtimes.append(created['metadata']['runtime'])
        cli_pid = created['status']['recorder_pid']
        assert 'still in use' in result([prefix / 'uninstall.sh'], ok=False)['error']
        assert runtime.exists()
        assert host('inspect', {'session': sessions[0]})['result']['status']['recorder_pid'] == cli_pid
        # A distinct executable tests retention of the release used by the running CLI.
        updated_binary = temp / 'updated-runtime'
        original = BIN.read_bytes()
        updated = original.replace(b'Unrecognized EAM installation', b'Unrecognized EAM INSTALLATION')
        assert updated != original
        updated_binary.write_bytes(updated)
        updated_binary.chmod(0o700)
        if platform.system() == 'Darwin':
            run(['codesign', '--force', '--sign', '-', updated_binary])
        updated_package = temp / 'updated.run'
        run(['python3', ROOT / 'scripts/build-host-installer.py', '--binary', updated_binary, '--output', updated_package])
        assert result(['bash', updated_package, *options])['state'] == 'installed'
        assert runtime.resolve() != first_release and first_release.exists()
        assert host('inspect', {'session': sessions[0]})['result']['status']['recorder_pid'] == cli_pid
        assert 'still in use' in result([prefix / 'uninstall.sh'], ok=False)['error']
        host('stop', {'session': sessions[0]})
        assert result([prefix / 'uninstall.sh'])['state'] == 'uninstalled'
        assert not runtime.is_symlink()
        assert Path(sessions[0], 'session.json').exists()
        assert not (prefix / 'releases').exists()
        assert result(['bash', package, '--uninstall', '--prefix', prefix])['state'] == 'not_installed'
        assert result(['bash', package, *options, '--no-start'])['state'] == 'installed'
        assert result([runtime, 'host-daemon', 'status', root])['state'] == 'stopped'
        assert result(['bash', package, '--uninstall', '--prefix', prefix])['state'] == 'uninstalled'
        print('PASS: self-extraction, platform/checksum, collisions, reinstall, live-session protection, upgrade, uninstall, records preserved')
    finally:
        cleanup_runtime = runtime if runtime.exists() else BIN
        if root.exists():
            for session in sessions:
                run([cleanup_runtime, 'host', 'stop'], {'root': str(root), 'session': session})
            run([cleanup_runtime, 'host-daemon', 'stop', root])
        for directory in session_runtimes:
            shutil.rmtree(directory, ignore_errors=True)
