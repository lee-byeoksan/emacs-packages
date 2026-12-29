using System.IO.Pipes;
using System.Threading.Channels;

sealed class Terminal
{
    readonly ConPty pty;
    readonly object gate = new();
    readonly MemoryStream replay = new();
    bool overflow, ended;
    Channel<byte[]>? viewer;
    public int Pid { get; }
    public bool Attached { get { lock (gate) return viewer != null; } }
    public Terminal(string exe, string[] args, string cwd)
    {
        pty = new ConPty(exe, args, cwd);
        Pid = pty.Child.Id;
    }
    public void Watch(Action onExit)
    {
        _ = Task.Run(() =>
        {
            using var output = pty.Output;
            byte[] buf = new byte[16384];
            try
            {
                int n;
                while ((n = output.Read(buf)) != 0) lock (gate)
                {
                    if (!overflow)
                    {
                        if (replay.Length + n <= 5242880) replay.Write(buf, 0, n);
                        else { overflow = true; replay.SetLength(0); }
                    }
                    // A stalled SSH display must never block a detached CLI.
                    if (viewer != null && !viewer.Writer.TryWrite(buf[..n])) viewer.Writer.TryComplete();
                }
            }
            catch (IOException) { }
            finally { lock (gate) { ended = true; viewer?.Writer.TryComplete(); } }
        });
        _ = Task.Run(async () =>
        {
            await pty.Child.WaitForExitAsync();
            try { onExit(); }
            finally { pty.Dispose(); }
        });
    }
    public void Stop()
    {
        if (!pty.Child.HasExited) pty.Child.Kill(true);
        if (!pty.Child.WaitForExit(5000)) throw new IOException("CLI stop not confirmed");
    }
    public async Task Attach(Stream pipe)
    {
        var queue = Channel.CreateBounded<byte[]>(64);
        bool redraw;
        lock (gate)
        {
            if (ended || viewer != null) throw new IOException("Display unavailable");
            viewer = queue;
            redraw = overflow;
            if (!overflow) queue.Writer.TryWrite(replay.ToArray());
        }
        using var cancel = new CancellationTokenSource();
        try
        {
            await pipe.WriteAsync("OK\n"u8.ToArray());
            var send = Task.Run(async () =>
            {
                await foreach (var block in queue.Reader.ReadAllAsync(cancel.Token))
                    await pipe.WriteAsync(block, cancel.Token);
            });
            var receive = Task.Run(async () =>
            {
                byte[] header = new byte[5];
                while (true)
                {
                    await pipe.ReadExactlyAsync(header, cancel.Token);
                    if (header[0] == 'R')
                    {
                        int w = BitConverter.ToUInt16(header, 1), h = BitConverter.ToUInt16(header, 3);
                        if (redraw)
                        {
                            pty.Resize(w, h + 1);
                            await Task.Delay(100, cancel.Token);
                            redraw = false;
                        }
                        pty.Resize(w, h);
                    }
                    else
                    {
                        int n = BitConverter.ToInt32(header, 1);
                        if (header[0] != 'I' || n < 1 || n > 16384) throw new IOException("Invalid input frame");
                        byte[] data = new byte[n];
                        await pipe.ReadExactlyAsync(data, cancel.Token);
                        pty.Input.Write(data);
                    }
                }
            });
            await Task.WhenAny(send, receive);
            cancel.Cancel();
            try { await Task.WhenAll(send, receive); }
            catch (Exception e) when (e is IOException or OperationCanceledException or ObjectDisposedException) { }
        }
        finally
        {
            cancel.Cancel();
            lock (gate) { viewer = null; }
        }
    }
    public static async Task Display(Stream pipe)
    {
        var restore = ConPty.RawConsole();
        var output = Console.OpenStandardOutput();
        var input = Console.OpenStandardInput();
        var writeLock = new object();
        void Frame(byte[] header, byte[]? data = null, int n = 0)
        {
            lock (writeLock)
            {
                pipe.Write(header);
                if (data != null) pipe.Write(data, 0, n);
            }
        }
        try
        {
            var sizes = Task.Run(async () =>
            {
                int cols = -1, rows = -1;
                while (true)
                {
                    int w = Console.IsOutputRedirected ? 120 : Console.WindowWidth;
                    int h = Console.IsOutputRedirected ? 36 : Console.WindowHeight;
                    if (cols != w || rows != h)
                    {
                        Frame([(byte)'R', .. BitConverter.GetBytes((ushort)w), .. BitConverter.GetBytes((ushort)h)]);
                        cols = w; rows = h;
                    }
                    await Task.Delay(150);
                }
            });
            var keys = Task.Run(() =>
            {
                byte[] bytes = new byte[16384];
                int n;
                while ((n = input.Read(bytes)) != 0)
                    Frame([(byte)'I', .. BitConverter.GetBytes(n)], bytes, n);
            });
            await await Task.WhenAny(keys, sizes, pipe.CopyToAsync(output));
        }
        finally { restore(); }
    }
}
