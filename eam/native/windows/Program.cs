using System.Diagnostics;
using System.IO.Pipes;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Security.Principal;

static class Host
{
    const string PipePrefix = "eam-host-v1-";
    static readonly string Home = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
    static readonly string Pipe = PipePrefix + Hash((Home + "|" + AppContext.BaseDirectory).ToUpperInvariant())[..24];
    static readonly object Gate = new();
    static readonly Dictionary<string, Terminal> Live = new(StringComparer.OrdinalIgnoreCase);
    static volatile bool closing;
    static string Hash(string s) => Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(s)));
    static string Required(JsonObject q, string field) =>
        q[field]?.GetValue<string>() ?? throw new Exception("Missing " + field);
    public static string Expand(string path)
    {
        // Codex may report a canonical Win32 path with the extended drive prefix.
        if (path.StartsWith(@"\\?\") && path.Length >= 7 && char.IsAsciiLetter(path[4]) && path[5] == ':' && path[6] == '\\')
            path = path[4..];
        if (path.StartsWith("~/") || path.StartsWith(@"~\")) path = Path.Combine(Home, path[2..]);
        if (!Path.IsPathFullyQualified(path) || path.StartsWith(@"\\"))
            throw new Exception("Use ~/ or an absolute local drive path");
        return Path.TrimEndingDirectorySeparator(Path.GetFullPath(path));
    }
    static string Root(JsonObject q) => Expand(q["root"]?.GetValue<string>() ?? "~/.eam/persistent");
    static string Metadata(string path) => Path.Combine(path, "eam-windows.json");
    static JsonObject Read(string path) => JsonNode.Parse(File.ReadAllText(Metadata(path)))!.AsObject();
    static void Save(string path, JsonObject data)
    {
        var tmp = Path.Combine(path, Guid.NewGuid() + ".tmp");
        File.WriteAllText(tmp, data.ToJsonString());
        File.Move(tmp, Metadata(path), true);
    }
    static string Session(JsonObject q, string key = "session")
    {
        var path = Expand(Required(q, key));
        var name = Path.GetFileName(path);
        if (!string.Equals(Path.GetDirectoryName(path), Root(q), StringComparison.OrdinalIgnoreCase)
            || !name.StartsWith("ssh-") || !Guid.TryParseExact(name[4..], "N", out _)
            || (File.GetAttributes(path) & FileAttributes.ReparsePoint) != 0)
            throw new Exception("Invalid session directory");
        return path;
    }
    static JsonObject Describe(string path)
    {
        var m = Read(path);
        Live.TryGetValue(path, out var t);
        var state = t != null ? "running" : (bool?)m["failed"] == true ? "failed" : m["stopped"]?.GetValue<bool>() == true ? "stopped" : "interrupted";
        m["session"] = path;
        m["state"] = state;
        m["attached_clients"] = t?.Attached == true ? 1 : 0;
        return m;
    }
    static object Inspect(string path)
    {
        var m = Describe(path);
        return new
        {
            session = path,
            metadata = m,
            status = new
            {
                state = m["state"],
                attached_clients = m["attached_clients"],
                recorder_pid = m["pid"]
            }
        };
    }
    static string FindExe(string name)
    {
        if (name.Contains('/') || name.Contains('\\'))
        {
            string file = Expand(name);
            if (file.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) && File.Exists(file)) return file;
        }
        else
        {
            foreach (var dir in (Environment.GetEnvironmentVariable("PATH") ?? "").Split(';')
                      .Append(Path.Combine(Home, ".local", "bin")))
            {
                if (!Path.IsPathFullyQualified(dir)) continue;
                string file = Path.Combine(dir, name.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) ? name : name + ".exe");
                if (File.Exists(file)) return file;
            }
        }
        // npm wraps Codex in a .cmd file. Launch its native binary directly.
        if (name == "codex")
        {
            var npm = Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData);
            var arch = RuntimeInformation.ProcessArchitecture == Architecture.Arm64 ? "arm64" : "x64";
            var target = arch == "arm64" ? "aarch64-pc-windows-msvc" : "x86_64-pc-windows-msvc";
            var modules = Path.Combine(npm, "npm", "node_modules", "@openai", "codex");
            foreach (var dir in new[] { Path.Combine(modules, "node_modules", "@openai", "codex-win32-" + arch), modules })
            {
                var file = Path.Combine(dir, "vendor", target, "codex", "codex.exe");
                if (File.Exists(file)) return file;
            }
        }
        throw new Exception("Windows CLI not found. Configure an absolute .exe path for " + name);
    }
    static string Profile(string provider)
    {
        bool codex = provider == "Codex";
        return Expand(Environment.GetEnvironmentVariable(codex ? "CODEX_HOME" : "CLAUDE_CONFIG_DIR")
            ?? Path.Combine(Home, codex ? ".codex" : ".claude"));
    }
    // Only accept saved, same-project main CLI conversations.
    static bool Verified(JsonObject m, string id)
    {
        if (!Guid.TryParseExact(id, "D", out _)) return false;
        bool codex = Required(m, "provider") == "Codex";
        string root = Path.Combine(Required(m, "auth_root"), codex ? "sessions" : "projects");
        if (!Directory.Exists(root)) return false;
        var options = new EnumerationOptions
        {
            RecurseSubdirectories = true,
            MaxRecursionDepth = codex ? 3 : 1,
            AttributesToSkip = FileAttributes.ReparsePoint
        };
        foreach (var path in Directory.EnumerateFiles(root, codex ? "rollout-*-" + id + ".jsonl" : id + ".jsonl", options))
        {
            using var f = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            using var reader = new StreamReader(f);
            for (int i = 0; i < 128 && reader.ReadLine() is string line; i++)
            {
                if (line.Length > 1048576) return false;
                var r = JsonNode.Parse(line)!;
                if (codex)
                {
                    if ((string?)r["type"] != "session_meta") return false;
                    r = r["payload"]!;
                    if ((string?)r["source"] != "cli" || (string?)r["id"] != id) return false;
                }
                else
                {
                    if ((string?)r["type"] is not ("user" or "assistant")) continue;
                    if ((bool?)r["isSidechain"] == true || (string?)r["sessionId"] != id) return false;
                }
                return string.Equals(Expand((string)r["cwd"]!), Required(m, "directory"), StringComparison.OrdinalIgnoreCase);
            }
        }
        return false;
    }

    static object Start(JsonObject q)
    {
        string id = Required(q, "request_id");
        if (!Guid.TryParseExact(id, "N", out _)) throw new Exception("Invalid request ID");
        string root = Root(q), path = Path.Combine(root, "ssh-" + id);
        string hash = Hash(q.ToJsonString());
        if (File.Exists(Metadata(path)))
        {
            var previous = Read(path);
            if ((bool?)previous["failed"] == true) throw new Exception("Previous start failed; create a new session");
            if (Required(previous, "request") != hash) throw new Exception("Request ID conflict");
            return Inspect(path);
        }
        JsonObject m;
        string? resume = null;
        if (q["resume_session"] != null)
        {
            string old = Session(q, "resume_session");
            if (Live.ContainsKey(old)) throw new Exception("Already running; attach instead");
            m = Read(old);
            if ((bool?)m["failed"] == true) throw new Exception("Cannot resume a failed start");
            resume = Required(m, "resume_id");
            if (Required(m, "auth_root") != Profile(Required(m, "provider")) || !Verified(m, resume))
                throw new Exception("Cannot verify saved conversation");
        }
        else
        {
            string provider = Required(q, "provider");
            if (provider is not ("Claude" or "Codex")) throw new Exception("Unsupported provider");
            m = new JsonObject
            {
                ["provider"] = provider,
                ["name"] = (string?)q["name"] ?? "",
                ["directory"] = Expand(Required(q, "directory")),
                ["auth_root"] = Profile(provider),
                ["executable"] = FindExe((string?)q["executable"] ?? provider.ToLowerInvariant())
            };
        }
        string cwd = Required(m, "directory");
        if (!Directory.Exists(cwd)) throw new Exception("Missing project directory");
        bool codex = Required(m, "provider") == "Codex";
        var cli = new List<string>();
        if (codex)
        {
            // Pass only the callback destination, not credentials or conversation text.
            cli.AddRange(["-c", "notify=" + JsonSerializer.Serialize(new[] { Environment.ProcessPath!, "notify", root, path })]);
        }
        else if (resume == null)
        {
            m["resume_id"] = Guid.NewGuid().ToString();
            cli.AddRange(["--session-id", Required(m, "resume_id")]);
        }
        if (resume != null) cli.AddRange([codex ? "resume" : "--resume", resume]);
        if (Directory.Exists(path)) throw new Exception("Incomplete previous start; inspect session");
        Directory.CreateDirectory(path);
        m["request"] = hash; m["created_at"] = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        m["stopped"] = false; m.Remove("pid");
        Save(path, m);
        Terminal terminal;
        try { terminal = new Terminal(Required(m, "executable"), cli.ToArray(), cwd); }
        catch
        {
            m["failed"] = true; Save(path, m);
            throw;
        }
        Live.Add(path, terminal);
        terminal.Watch(() =>
        {
            lock (Gate)
            {
                Live.Remove(path);
                var ended = Read(path); ended["stopped"] = true; Save(path, ended);
            }
        });
        m["pid"] = terminal.Pid;
        Save(path, m);
        return Inspect(path);
    }

    static object Dispatch(string action, JsonObject q)
    {
        string root = Root(q);
        if (closing) throw new Exception("Host stopping");
        switch (action)
        {
            case "probe": return new { os = "windows", arch = RuntimeInformation.OSArchitecture.ToString(), root };
            case "list":
                {
                    var sessions = new List<JsonObject>(); var unverified = new List<string>();
                    if (Directory.Exists(root)) foreach (var path in Directory.EnumerateDirectories(root, "ssh-*"))
                    {
                        try
                        {
                            var item = new JsonObject { ["root"] = root, ["session"] = path };
                            sessions.Add(Describe(Session(item)));
                        }
                        catch { unverified.Add(path); }
                    }
                    return new { sessions, unverified };
                }
            case "inspect": return Inspect(Session(q));
            case "start": return Start(q);
            case "notify":
                {
                    string path = Session(q), id = Required(q, "id");
                    var m = Read(path);
                    if (Required(m, "provider") == "Codex" && Verified(m, id)) { m["resume_id"] = id; Save(path, m); }
                    return new { ok = true };
                }
            case "stop":
                {
                    string path = Session(q);
                    if (Live.TryGetValue(path, out var t)) t.Stop();
                    var m = Read(path); m["stopped"] = true; Save(path, m);
                    return new { state = "stopped" };
                }
            case "shutdown":
                if (Live.Count != 0) throw new Exception("Stop active CLI sessions before updating");
                return new { state = "stopped" };
            default: throw new Exception("Unknown action");
        }
    }

    static async Task<string> Line(Stream s)
    {
        using var bytes = new MemoryStream();
        byte[] b = new byte[1];
        using var deadline = new CancellationTokenSource(20000);
        while (bytes.Length < 1048576 && await s.ReadAsync(b, deadline.Token) != 0)
        {
            if (b[0] == 10) return Encoding.UTF8.GetString(bytes.ToArray());
            bytes.WriteByte(b[0]);
        }
        throw new IOException("Incomplete or oversized host message");
    }
    static Task Send(Stream s, object reply) =>
        s.WriteAsync(Encoding.UTF8.GetBytes(JsonSerializer.Serialize(reply) + "\n")).AsTask();
    static async Task Handle(NamedPipeServerStream pipe)
    {
        using (pipe)
        {
            try
            {
                var req = JsonNode.Parse(await Line(pipe))!.AsObject();
                var action = Required(req, "action"); var q = req["request"]!.AsObject();
                if (action == "attach")
                {
                    Terminal t;
                    lock (Gate) t = Live[Session(q)];
                    await t.Attach(pipe);
                }
                else
                {
                    object reply;
                    lock (Gate)
                    {
                        reply = Dispatch(action, q);
                        if (action == "shutdown")
                        {
                            pipe.Write(Encoding.UTF8.GetBytes(JsonSerializer.Serialize(new { host_protocol = 1, result = reply }) + "\n"));
                            closing = true;
                            return;
                        }
                    }
                    await Send(pipe, new { host_protocol = 1, result = reply });
                }
            }
            catch (Exception e)
            {
                try { await Send(pipe, new { host_protocol = 1, error = e.Message }); } catch (IOException) { }
            }
        }
    }
    static async Task Serve()
    {
        using var guard = new FileStream(Path.Combine(AppContext.BaseDirectory, "server.lock"), FileMode.OpenOrCreate, FileAccess.Write, FileShare.None);
        while (!closing)
        {
            var pipe = new NamedPipeServerStream(Pipe, PipeDirection.InOut, 64, PipeTransmissionMode.Byte,
                PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly, 65536, 65536);
            using var tick = new CancellationTokenSource(1000);
            try { await pipe.WaitForConnectionAsync(tick.Token); }
            catch (OperationCanceledException) { pipe.Dispose(); continue; }
            _ = Task.Run(() => Handle(pipe));
        }
    }
    static async Task Connect(NamedPipeClientStream pipe, string action)
    {
        try { await pipe.ConnectAsync(350); }
        catch (TimeoutException) when (OperatingSystem.IsWindows() && action is not ("notify" or "ready" or "shutdown"))
        {
            // Do not restart a release being replaced by the installer.
            var installation = Path.GetFullPath(Path.Combine(AppContext.BaseDirectory, ".."));
            using var guard = new FileStream(Path.Combine(installation, "install.lock"),
                FileMode.Open, FileAccess.Read, FileShare.Read);
            var current = File.ReadAllText(Path.Combine(installation, "current.txt"));
            if (!string.Equals(current, new DirectoryInfo(AppContext.BaseDirectory).Name, StringComparison.OrdinalIgnoreCase))
                throw new Exception("EAM installation changed. Retry the connection.");
            var task = "EAM-Host-" + WindowsIdentity.GetCurrent().User!.Value;
            var start = new ProcessStartInfo(Path.Combine(Environment.SystemDirectory, "schtasks.exe"))
            {
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardOutput = true,
                ArgumentList = { "/Run", "/TN", task }
            };
            using var launch = Process.Start(start)!;
            if (!launch.WaitForExit(4000) || launch.ExitCode != 0) throw new Exception("Start the EAM user task in Task Scheduler");
            await pipe.ConnectAsync(8000);
        }
    }
    static async Task<int> Main(string[] args)
    {
        try
        {
            if (args[0] == "serve") { await Serve(); return 0; }
            Console.InputEncoding = new UTF8Encoding(false);
            Console.OutputEncoding = new UTF8Encoding(false);
            string action = args[0];
            JsonObject q = action switch
            {
                "attach" => JsonNode.Parse(Encoding.UTF8.GetString(Convert.FromBase64String(args[1])))!.AsObject(),
                "notify" => new JsonObject
                {
                    ["root"] = args[1],
                    ["session"] = args[2],
                    ["id"] = (string?)JsonNode.Parse(args[3])!["thread-id"]
                },
                "shutdown" or "ready" => new JsonObject(),
                _ => JsonNode.Parse(Console.ReadLine()!)!.AsObject()
            };
            // Elevated OpenSSH tokens can have Administrators as their default
            // owner. The interactive task runs as the actual user. Check the
            // pipe owner against that SID before sending any request.
            using var pipe = OperatingSystem.IsWindows()
                ? new NamedPipeClientStream(".", Pipe, PipeDirection.InOut, PipeOptions.Asynchronous,
                    TokenImpersonationLevel.Identification)
                : new NamedPipeClientStream(".", Pipe, PipeDirection.InOut, PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly);
            try { await Connect(pipe, action); }
            catch (TimeoutException) { Console.WriteLine("EAM_OFFLINE"); return 45; }
            if (OperatingSystem.IsWindows())
            {
                using var identity = WindowsIdentity.GetCurrent();
                var owner = pipe.GetAccessControl().GetOwner(typeof(SecurityIdentifier));
                if (identity.User == null || !identity.User.Equals(owner))
                    throw new UnauthorizedAccessException("EAM daemon owner differs from the SSH user");
            }
            await Send(pipe, new { action = action == "ready" ? "probe" : action, request = q });
            var line = await Line(pipe);
            if (action == "attach" && line == "OK")
            {
                await Terminal.Display(pipe);
                return 0;
            }
            if (action != "notify") Console.WriteLine(line);
            return JsonNode.Parse(line)!["error"] == null ? 0 : 1;
        }
        catch (Exception e) { Console.Error.WriteLine(e.Message); return 1; }
    }
}
