using Microsoft.Win32.SafeHandles;
using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;

// ConPTY requires synchronous handles. Drain output on a separate thread,
// including while ClosePseudoConsole is flushing the final screen.
sealed class ConPty : IDisposable
{
    [StructLayout(LayoutKind.Sequential)]
    struct Startup
    {
        public int cb;
        public IntPtr reserved, desktop, title;
        public int x, y, width, height, cols, rows, fill, flags;
        public short show, count;
        public IntPtr bytes, stdin, stdout, stderr, attributes;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct ProcessInfo { public IntPtr process, thread; public int pid, tid; }

    [DllImport("kernel32", SetLastError = true)] static extern bool CreatePipe(out SafeFileHandle read, out SafeFileHandle write, IntPtr security, int size);
    [DllImport("kernel32")] static extern int CreatePseudoConsole(int size, SafeFileHandle input, SafeFileHandle output, int flags, out IntPtr console);
    [DllImport("kernel32")] static extern int ResizePseudoConsole(IntPtr console, int size);
    [DllImport("kernel32")] static extern void ClosePseudoConsole(IntPtr console);
    [DllImport("kernel32", SetLastError = true)] static extern bool InitializeProcThreadAttributeList(IntPtr list, int count, int flags, ref nuint size);
    [DllImport("kernel32", SetLastError = true)] static extern bool UpdateProcThreadAttribute(IntPtr list, int flags, nuint attribute, IntPtr value, nuint size, IntPtr previous, IntPtr returned);
    [DllImport("kernel32")] static extern void DeleteProcThreadAttributeList(IntPtr list);
    [DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)] static extern bool CreateProcessW(string app, StringBuilder command, IntPtr process, IntPtr thread, bool inherit, int flags, IntPtr env, string cwd, ref Startup startup, out ProcessInfo info);
    [DllImport("kernel32")] static extern bool CloseHandle(IntPtr handle);
    [DllImport("kernel32")] static extern IntPtr GetStdHandle(int id);
    [DllImport("kernel32")] static extern bool GetConsoleMode(IntPtr handle, out uint mode);
    [DllImport("kernel32")] static extern bool SetConsoleMode(IntPtr handle, uint mode);

    public static Action RawConsole()
    {
        var input = GetStdHandle(-10);
        var output = GetStdHandle(-11);
        bool ttyIn = GetConsoleMode(input, out uint m);
        bool ttyOut = GetConsoleMode(output, out uint n);
        if (ttyIn) SetConsoleMode(input, 0x200); // ENABLE_VIRTUAL_TERMINAL_INPUT
        if (ttyOut) SetConsoleMode(output, n | 5);
        return () => { if (ttyIn) SetConsoleMode(input, m); if (ttyOut) SetConsoleMode(output, n); };
    }

    static void Check(bool ok) { if (!ok) throw new Win32Exception(Marshal.GetLastWin32Error()); }
    static int Size(int width, int height) => Math.Clamp(width, 2, 1000) | (Math.Clamp(height, 2, 1000) << 16);
    IntPtr console;
    readonly object gate = new();
    public readonly FileStream Input, Output;
    public readonly Process Child;
    public void Resize(int w, int h)
    {
        lock (gate) if (console != IntPtr.Zero)
            Marshal.ThrowExceptionForHR(ResizePseudoConsole(console, Size(w, h)));
    }
    public ConPty(string app, string[] args, string cwd)
    {
        Check(CreatePipe(out var read, out var input, IntPtr.Zero, 0));
        using var childInput = read;
        Input = new FileStream(input, FileAccess.Write, 1);
        try
        {
            Check(CreatePipe(out var output, out var write, IntPtr.Zero, 0));
            using var childOutput = write;
            Output = new FileStream(output, FileAccess.Read, 1);
            Marshal.ThrowExceptionForHR(CreatePseudoConsole(Size(120, 36), read, write, 0, out console));
            nuint length = 0;
            InitializeProcThreadAttributeList(IntPtr.Zero, 1, 0, ref length);
            var startup = new Startup { cb = Marshal.SizeOf<Startup>(), attributes = Marshal.AllocHGlobal((int)length) };
            bool ready = false;
            try
            {
                Check(ready = InitializeProcThreadAttributeList(startup.attributes, 1, 0, ref length));
                Check(UpdateProcThreadAttribute(startup.attributes, 0, 0x00020016, console, (nuint)IntPtr.Size, IntPtr.Zero, IntPtr.Zero));
                var cmd = new StringBuilder(string.Join(" ", args.Prepend(app).Select(Quote)));
                Check(CreateProcessW(app, cmd, IntPtr.Zero, IntPtr.Zero, false, 0x80000, IntPtr.Zero, cwd, ref startup, out var info));
                try { Child = Process.GetProcessById(info.pid); _ = Child.Handle; }
                finally { CloseHandle(info.thread); CloseHandle(info.process); }
            }
            finally
            {
                if (ready) DeleteProcThreadAttributeList(startup.attributes);
                Marshal.FreeHGlobal(startup.attributes);
            }
        }
        catch { Dispose(); Output?.Dispose(); throw; }
    }

    // Win32 argv quoting, including embedded quotes in Codex notify JSON.
    static string Quote(string arg)
    {
        var s = new StringBuilder("\"");
        int slashes = 0;
        foreach (char c in arg)
        {
            if (c == '\\') { slashes++; continue; }
            if (c == '"') s.Append('\\', slashes + 1);
            s.Append('\\', slashes).Append(c);
            slashes = 0;
        }
        return s.Append('\\', 2 * slashes).Append('"').ToString();
    }
    public void Dispose()
    {
        IntPtr h;
        lock (gate) { h = console; console = IntPtr.Zero; }
        if (h != IntPtr.Zero) ClosePseudoConsole(h);
        Input.Dispose();
        Child?.Dispose();
    }
}
