#!/usr/bin/env python3
"""Offline manager daemon lifecycle and socket protocol tests with a fake CLI."""
import concurrent.futures
import json
import os
from pathlib import Path
import shutil
import signal
import socket
import struct
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
BIN = Path(os.environ.get('EAM_NATIVE_BIN', ROOT / 'native/target/debug/eam-runtime'))
FIXTURE = Path(os.environ.get('EAM_NATIVE_FIXTURE', BIN.parent / 'examples/fixture'))

def invoke(args, payload=None, ok=True):
    output = subprocess.run([str(BIN), *args], input=json.dumps(payload) if payload is not None else None,
                            capture_output=True, text=True, timeout=55)
    value = json.loads(output.stdout)
    assert (output.returncode == 0) == ok, value
    return value

def receive(sock):
    def exact(n):
        data = b''
        while len(data) < n:
            chunk = sock.recv(n - len(data))
            assert chunk, 'truncated reply'
            data += chunk
        return data
    return json.loads(exact(struct.unpack('!I', exact(4))[0]))

def wait(predicate):
    until = time.monotonic() + 5
    while time.monotonic() < until:
        if predicate():
            return
        time.sleep(.025)
    assert predicate()

with tempfile.TemporaryDirectory(prefix="eam-manager 한글 ' ") as temp:
    root = str(Path(temp) / 'sessions')
    runtimes, sessions = set(), []
    def manager(action, ok=True):
        return invoke(['host-daemon', action, root], ok=ok)
    def host(action, q=None, ok=True):
        return invoke(['host', action], dict(q or {}, root=root), ok=ok)
    def descriptor():
        info = json.loads(Path(root, '.host-daemon.json').read_text())
        runtimes.add(info['runtime'])
        return info
    def connection(info):
        sock = socket.socket(socket.AF_UNIX)
        sock.settimeout(5)
        sock.connect(str(Path(info['runtime']) / 'host.sock'))
        return sock
    try:
        assert manager('status')['state'] == 'stopped'
        assert not Path(root).exists(), 'status should not bootstrap a missing root'
        with concurrent.futures.ThreadPoolExecutor(max_workers=4) as executor:
            starts = list(executor.map(lambda _: manager('start'), range(4)))
        first = starts[0]
        assert all(start['instance'] == first['instance'] for start in starts)
        assert manager('start')['instance'] == first['instance']
        info = descriptor()
        assert Path(root).stat().st_mode & 0o077 == 0
        assert Path(info['runtime']).stat().st_mode & 0o077 == 0
        assert host('probe')['instance'] == first['instance']
        # A bad client cannot issue a command with a stale or wrong instance token.
        with connection(info) as sock:
            data = json.dumps(dict(protocol=1, instance='wrong', action='shutdown', request={})).encode()
            sock.sendall(struct.pack('!I', len(data)) + data)
            assert 'mismatch' in receive(sock)['error']
        with connection(info) as sock:
            sock.sendall(struct.pack('!I', 65537))
            assert 'limit' in receive(sock)['error']
        assert manager('status')['state'] == 'running'
        # Invalid discovery metadata with a live lock must not replace/kill the owner.
        discovery = Path(root, '.host-daemon.json')
        discovery.write_text(json.dumps(dict(info, protocol=999)))
        try:
            assert 'descriptor' in host('probe', ok=False)['error']
        finally:
            discovery.write_text(json.dumps(info))
        assert manager('status')['instance'] == first['instance']
        # Frozen manager status is bounded and does not kill the live owner.
        os.kill(info['pid'], signal.SIGSTOP)
        try:
            before = time.monotonic()
            assert manager('status', ok=False)['error']
            assert time.monotonic() - before < 10
        finally:
            os.kill(info['pid'], signal.SIGCONT)
        assert manager('status')['instance'] == first['instance']
        # Independent clients share one manager; no sequential UI-wide dependency.
        with concurrent.futures.ThreadPoolExecutor(max_workers=4) as executor:
            replies = list(executor.map(lambda _: host('probe'), range(8)))
        assert all(reply['instance'] == first['instance'] for reply in replies)
        request = dict(request_id='1'*32, provider='Claude', directory=temp,
                       executable=str(FIXTURE), telemetry=False)
        started = host('start', request)['result']
        path = started['session']
        sessions.append(path)
        runtimes.add(started['metadata']['runtime'])
        cli_pid = started['status']['recorder_pid']
        # Normal manager shutdown preserves the CLI, then on-demand restart reuses it.
        assert manager('stop')['sessions_preserved']
        assert manager('status')['state'] == 'stopped'
        resumed_manager = host('inspect', {'session': path})
        assert resumed_manager['instance'] != first['instance']
        assert resumed_manager['result']['status']['recorder_pid'] == cli_pid
        info = descriptor()
        # Crash leaves stale descriptor/socket. Lifetime lock permits safe replacement.
        os.kill(info['pid'], signal.SIGKILL)
        wait(lambda: manager('status')['state'] == 'stopped')
        restarted = host('start', request)
        assert restarted['instance'] != info['instance']
        assert restarted['result']['status']['recorder_pid'] == cli_pid
        info = descriptor()
        # Client goes away after submitting a creation: worker result stays discoverable.
        abandoned = dict(request, request_id='2'*32)
        with connection(info) as sock:
            data = json.dumps(dict(protocol=1, instance=info['instance'], action='start', request=abandoned)).encode()
            sock.sendall(struct.pack('!I', len(data)) + data)
            sock.shutdown(socket.SHUT_WR)
            # Deliberately do not receive the result.
            time.sleep(.15)
        retried = host('start', abandoned)['result']
        sessions.append(retried['session'])
        runtimes.add(retried['metadata']['runtime'])
        assert len(host('list')['result']['sessions']) == 2
        assert host('start', abandoned)['result']['metadata']['id'] == retried['metadata']['id']
        assert host('start', dict(abandoned, directory='/different'), ok=False)['error']
        # A resume profile applies only to its worker, never to later new sessions.
        host('stop', {'session': path})
        metadata_file = Path(path, 'session.json')
        metadata = json.loads(metadata_file.read_text())
        original_profile = metadata['auth_root']
        metadata['auth_root'] = str(Path(temp) / 'special-profile')
        metadata['auth_root_override'] = True
        metadata_file.write_text(json.dumps(metadata))
        conversation = '12345678-1234-1234-1234-123456789abc'
        transcript = Path(metadata['auth_root'], 'projects', 'test', conversation + '.jsonl')
        transcript.parent.mkdir(parents=True)
        transcript.write_text(json.dumps(dict(type='user', sessionId=conversation, cwd=temp)) + '\n')
        Path(path, 'telemetry.json').write_text(json.dumps({'id': conversation}))
        resumed = host('start', dict(request_id='3'*32, resume_session=path, telemetry=False))['result']
        sessions.append(resumed['session'])
        runtimes.add(resumed['metadata']['runtime'])
        assert resumed['metadata']['auth_root'] == metadata['auth_root']
        independent = host('start', dict(request, request_id='4'*32))['result']
        sessions.append(independent['session'])
        runtimes.add(independent['metadata']['runtime'])
        assert independent['metadata']['auth_root'] == original_profile
        print('PASS: singleton, protocol limits, concurrent clients, shutdown/crash survival, abandoned request retry, profile isolation')
    finally:
        for path in sessions:
            host('stop', {'session': path})
        if Path(root).exists():
            manager('stop')
        for runtime in runtimes:
            shutil.rmtree(runtime, ignore_errors=True)
