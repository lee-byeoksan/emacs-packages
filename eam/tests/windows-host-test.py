"""Run with Python 3 and .NET 10. Windows additionally exercises ConPTY."""
import base64
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
import uuid


def exercise(root):
    source = Path(__file__).resolve().parents[1] / "native/windows/EamHost.csproj"
    subprocess.run(["dotnet", "build", source, "-c", "Release", "-o", root], check=True)
    binary = ["dotnet", root / "eam-runtime.dll"]
    sessions = root / "test sessions"

    def call(action, *, expect_error=False, **data):
        result = subprocess.run([*binary, action], capture_output=True, timeout=10,
                                input=json.dumps(dict(root=str(sessions), **data)).encode() + b"\n")
        assert result.returncode == int(expect_error), result
        reply = json.loads(result.stdout)
        assert reply["host_protocol"] == 1
        return reply["error" if expect_error else "result"]

    daemon = subprocess.Popen([*binary, "serve"])
    try:
        assert call("probe")["root"] == str(sessions)
        assert call("list") == {"sessions": [], "unverified": []}
        assert call("start", request_id="invalid", expect_error=True)
        assert call("inspect", session=str(root), expect_error=True)
        assert call("stop", session=str(sessions / "../other"), expect_error=True)
        if os.name == "nt":
            compiler = Path(os.environ["WINDIR"]) / "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
            fixture = root / "fixture.exe"
            src = root / "fixture.cs"
            src.write_text('''using System;
class Fixture {
    static void Main() {
        Console.WriteLine("ready");
        while (Console.ReadLine() != null) Console.WriteLine("received-input");
    }
}''')
            subprocess.run([compiler, "/nologo", "/out:" + str(fixture), src], check=True)
            request = dict(provider="Claude", directory=str(root), executable=str(fixture),
                           request_id=uuid.uuid4().hex)
            first = call("start", **request)
            key = dict(session=first["session"])
            try:
                assert call("start", **request)["status"] == first["status"]
                assert len(call("list")["sessions"]) == 1
                assert call("shutdown", expect_error=True)
                payload = base64.b64encode(json.dumps(dict(root=str(sessions), **key)).encode()).decode()
                for _ in range(2):
                    client = subprocess.Popen([*binary, "attach", payload],
                                              stdin=subprocess.PIPE, stdout=subprocess.PIPE)
                    try:
                        client.stdin.write(b"hello\r")
                        client.stdin.flush()
                        time.sleep(1)
                        client.stdin.close()
                        client.wait(timeout=8)
                        assert client.returncode == 0
                        assert b"received-input" in client.stdout.read()
                    finally:
                        if client.poll() is None:
                            client.kill()
                            client.wait()
                    assert call("inspect", **key)["status"]["attached_clients"] == 0
            finally:
                assert call("stop", **key)["state"] == "stopped"
            assert call("inspect", **key)["status"]["state"] == "stopped"
        call("shutdown")
        assert daemon.wait(timeout=5) == 0
    finally:
        if daemon.poll() is None:
            daemon.kill()
            daemon.wait()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as temp:
        exercise(Path(temp).resolve())
    print("Windows host IPC passed", "with ConPTY" if os.name == "nt" else "(ConPTY skipped)")
