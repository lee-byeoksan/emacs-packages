#!/usr/bin/env python3
"""Real runtime/PTY host lifecycle, offline. Does not claim real SSH coverage."""
import json
import os
from pathlib import Path
import select
import signal
import sqlite3
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
BIN = Path(os.environ.get('EAM_NATIVE_BIN', ROOT / 'native/target/debug/eam-runtime'))
FIXTURE = Path(os.environ.get('EAM_NATIVE_FIXTURE', BIN.parent / 'examples/fixture'))

def call(action, payload, ok=True):
    payload = dict(payload, root=root)
    p = subprocess.run([str(BIN), 'host', action], input=json.dumps(payload),
                       text=True, capture_output=True, timeout=15)
    if not ok:
        assert p.returncode != 0, p.stdout
        return p.stdout
    assert p.returncode == 0, (p.stdout, p.stderr)
    reply = json.loads(p.stdout)
    assert reply['host_protocol'] == 1
    return reply['result']

def wait(check):
    end = time.monotonic() + 5
    while time.monotonic() < end:
        if check():
            return
        time.sleep(.025)
    assert check(), 'timeout'

def read_until(fd, needle):
    result = b''
    end = time.monotonic() + 5
    while needle not in result and time.monotonic() < end:
        if select.select([fd], [], [], .1)[0]:
            result += os.read(fd, 65536)
    assert needle in result, result

with tempfile.TemporaryDirectory(prefix="eam-host 한글 ' ") as temp:
    os.environ['CLAUDE_CONFIG_DIR'] = str(Path(temp) / 'claude')
    os.environ['CODEX_HOME'] = str(Path(temp) / 'codex')
    root = str(Path(temp) / 'sessions')
    paths, runtimes, displays = [], [], []
    def inspect(path):
        return call('inspect', {'session': path})
    def attach(path):
        master, slave = os.openpty()
        child = subprocess.Popen([str(BIN), 'host-attach', path], stdin=slave,
                                 stdout=slave, stderr=slave, start_new_session=True)
        os.close(slave)
        displays.append((child, master))
        read_until(master, b'READY')
        return child, master
    try:
        q = dict(root=root, request_id='a'*32, provider='Claude', directory=temp,
                 executable=str(FIXTURE), name='Linux / WSL', telemetry=False)
        first = call('start', q)
        path = first['session']
        paths.append(path)
        runtimes.append(first['metadata']['runtime'])
        pid = first['status']['recorder_pid']
        assert call('start', q)['status']['recorder_pid'] == pid  # lost reply retry
        assert 'different parameters' in call('start', dict(q, name='changed'), ok=False)
        assert len(call('list', {'root': root})['sessions']) == 1
        child, fd = attach(path)
        os.write(fd, '한글'.encode())
        read_until(fd, '한글'.encode())
        # Reject concurrent attach without breaking the owner.
        second = subprocess.run([str(BIN), 'host-attach', path], capture_output=True, timeout=5)
        assert second.returncode != 0
        assert inspect(path)['status']['attached_clients'] == 1
        call('start', dict(root=root, request_id='b'*32, resume_session=path), ok=False)
        child.send_signal(signal.SIGHUP)
        child.wait(timeout=5)
        wait(lambda: inspect(path)['status']['attached_clients'] == 0)
        assert inspect(path)['status']['recorder_pid'] == pid
        child2, fd2 = attach(path)
        os.write(fd2, b'z')
        read_until(fd2, b'z')
        assert inspect(path)['status']['recorder_pid'] == pid
        call('stop', {'session': path})
        child2.wait(timeout=5)
        assert call('list', {'root': root})['sessions'][0]['state'] == 'stopped'
        assert 'No recorded conversation ID' in call('start', dict(root=root, request_id='c'*32, resume_session=path), ok=False)
        # Simulate the existing provider callback, without making an AI call.
        conversation = '12345678-1234-1234-1234-123456789abc'
        transcript = Path(os.environ['CLAUDE_CONFIG_DIR'], 'projects', 'test', conversation + '.jsonl')
        transcript.parent.mkdir(parents=True)
        transcript.write_text(json.dumps(dict(type='user', sessionId=conversation, cwd=temp)) + '\n')
        Path(path, 'telemetry.json').write_text(json.dumps({'id': conversation}))
        resumed = call('start', dict(root=root, request_id='d'*32, resume_session=path, telemetry=False))
        paths.append(resumed['session'])
        runtimes.append(resumed['metadata']['runtime'])
        assert resumed['metadata']['resume_id'] == conversation
        assert resumed['metadata']['directory'] == first['metadata']['directory']
        assert resumed['metadata']['auth_root'] == first['metadata']['auth_root']
        launch = json.loads(Path(resumed['metadata']['runtime'], 'launch.json').read_text())
        assert launch['args'] == ['--resume', conversation]
        assert resumed['status']['recorder_pid'] != pid
        codex = call('start', dict(q, request_id='e'*32, provider='Codex'))
        paths.append(codex['session'])
        runtimes.append(codex['metadata']['runtime'])
        call('stop', {'session': codex['session']})
        profile = Path(os.environ['CODEX_HOME'])
        rollout = profile / 'sessions' / f'rollout-{conversation}.jsonl'
        rollout.parent.mkdir(parents=True)
        meta = dict(id=conversation, source='cli', cwd=temp)
        rollout.write_text(json.dumps(dict(type='session_meta', payload=meta)) + '\n')
        with sqlite3.connect(profile / 'state_5.sqlite') as db:
            db.execute('CREATE TABLE threads(id, cwd, rollout_path, source, archived)')
            db.execute("INSERT INTO threads VALUES(?,?,?,'cli',0)", (conversation, temp, str(rollout)))
        db.close()
        Path(codex['session'], 'telemetry.json').write_text(json.dumps({'id': conversation}))
        codex_resume = call('start', dict(root=root, request_id='f'*32,
                                         resume_session=codex['session'], telemetry=False))
        paths.append(codex_resume['session'])
        runtimes.append(codex_resume['metadata']['runtime'])
        codex_launch = json.loads(Path(codex_resume['metadata']['runtime'], 'launch.json').read_text())
        assert codex_launch['args'] == ['resume', conversation]
        assert codex_resume['metadata']['auth_root'] == codex['metadata']['auth_root']
        print('PASS: create, retry, UTF-8 attach, exclusive ownership, disconnect, reattach, stop, list, Claude/Codex resume')
    finally:
        for path in paths:
            call('stop', {'session': path})
        for child, fd in displays:
            if child.poll() is None:
                child.terminate()
                child.wait(timeout=5)
            os.close(fd)
        subprocess.run([str(BIN), 'host-daemon', 'stop', root], check=True, capture_output=True, timeout=55)
        import shutil
        for runtime in runtimes:
            shutil.rmtree(runtime, ignore_errors=True)
