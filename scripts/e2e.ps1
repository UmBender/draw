# Runs the Windows end-to-end suite (T204).
# Usage: ./scripts/e2e.ps1 [-Update] [case]
#
# The harness also calls it to act on the window of draw.exe (ADR-T214-1):
#   ./scripts/e2e.ps1 -Window <handle> -Width <w> -Height <h>
#   ./scripts/e2e.ps1 -Window <handle> -Capture <absolute path of a .ppm>
#   ./scripts/e2e.ps1 -Window <handle> -Repeat <virtual-key code>
param(
    [switch]$Update,
    [string]$Case = "",
    [long]$Window = 0,
    [int]$Width = 0,
    [int]$Height = 0,
    [string]$Capture = "",
    [int]$Repeat = 0
)

$ErrorActionPreference = "Stop"
Set-Location (Split-Path -Parent $PSScriptRoot)

if ($Window -ne 0) {
    Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

public static class E2eWindow
{
    [StructLayout(LayoutKind.Sequential)]
    struct Rect { public int Left, Top, Right, Bottom; }

    [StructLayout(LayoutKind.Sequential)]
    struct BitmapInfo
    {
        public uint Size;
        public int Width, Height;
        public ushort Planes, BitCount;
        public uint Compression, SizeImage;
        public int XPelsPerMeter, YPelsPerMeter;
        public uint ClrUsed, ClrImportant, Colors;
    }

    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll", SetLastError = true)] static extern bool GetWindowRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll", SetLastError = true)] static extern bool GetClientRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll", SetLastError = true)] static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern int GetSystemMetrics(int index);
    [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr window);
    [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr window, IntPtr dc);
    [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleDC(IntPtr dc);
    [DllImport("gdi32.dll")] static extern bool DeleteDC(IntPtr dc);
    [DllImport("gdi32.dll")] static extern IntPtr CreateDIBSection(IntPtr dc, ref BitmapInfo info, uint usage, out IntPtr bits, IntPtr section, uint offset);
    [DllImport("gdi32.dll")] static extern IntPtr SelectObject(IntPtr dc, IntPtr obj);
    [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr obj);
    [DllImport("user32.dll", SetLastError = true)] static extern bool PrintWindow(IntPtr window, IntPtr dc, uint flags);
    [DllImport("user32.dll", SetLastError = true)] static extern bool PostMessageW(IntPtr window, uint message, IntPtr wparam, IntPtr lparam);
    [DllImport("gdi32.dll")] static extern bool GdiFlush();
    [DllImport("dwmapi.dll")] static extern int DwmFlush();
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr window, uint attribute, out int value, uint size);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);

    static void Check(bool ok, string what)
    {
        if (!ok) throw new Win32Exception(Marshal.GetLastWin32Error(), what);
    }

    // Physical pixels, whatever the scale of the monitor (per monitor v2).
    static void UsePhysicalPixels()
    {
        SetThreadDpiAwarenessContext(new IntPtr(-4));
    }

    public static void Resize(long handle, int width, int height)
    {
        UsePhysicalPixels();
        IntPtr window = new IntPtr(handle);
        Rect outer, client;
        Check(GetWindowRect(window, out outer), "GetWindowRect");
        Check(GetClientRect(window, out client), "GetClientRect");
        int frameWidth = outer.Right - outer.Left - client.Right;
        int frameHeight = outer.Bottom - outer.Top - client.Bottom;
        // HWND_TOPMOST; SWP_NOACTIVATE | SWP_SHOWWINDOW.
        Check(SetWindowPos(window, new IntPtr(-1), 0, 0, width + frameWidth, height + frameHeight, 0x0050), "SetWindowPos");
        // The real pointer must not hover the window: the last corner.
        SetCursorPos(GetSystemMetrics(0) - 1, GetSystemMetrics(1) - 1);
    }

    // The auto-repeat of a held key: WM_KEYDOWN with the previous-state bit.
    public static void Repeat(long handle, int key)
    {
        Check(PostMessageW(new IntPtr(handle), 0x0100, new IntPtr(key), new IntPtr(0x40000001)), "PostMessageW");
    }

    public static void Capture(long handle, string path)
    {
        UsePhysicalPixels();
        IntPtr window = new IntPtr(handle);
        Rect client;
        Check(GetClientRect(window, out client), "GetClientRect");
        int width = client.Right, height = client.Bottom;

        // The last swapped frame reaches the screen with the next composition.
        DwmFlush();
        int flushed = DwmFlush();
        // DWMWA_CLOAKED: the compositor hides the window.
        int cloaked;
        int asked = DwmGetWindowAttribute(window, 14, out cloaked, 4);
        File.WriteAllText(path + ".txt", String.Format(
            "client {0}x{1} visible {2} cloaked {3} (0x{4:x8}) DwmFlush 0x{5:x8}\n",
            width, height, IsWindowVisible(window), cloaked, asked, flushed));

        BitmapInfo info = new BitmapInfo();
        info.Size = 40;
        info.Width = width;
        info.Height = -height; // rows from the top
        info.Planes = 1;
        info.BitCount = 32;
        byte[] bgrx = new byte[width * height * 4];
        IntPtr screen = GetDC(IntPtr.Zero);
        IntPtr memory = CreateCompatibleDC(screen);
        IntPtr bits;
        IntPtr bitmap = CreateDIBSection(screen, ref info, 0, out bits, IntPtr.Zero, 0);
        Check(bitmap != IntPtr.Zero, "CreateDIBSection");
        IntPtr previous = SelectObject(memory, bitmap);
        // PW_CLIENTONLY | PW_RENDERFULLCONTENT: the compositor's copy of the
        // window, Direct3D frames included, whatever covers it (ADR-T214-2).
        Check(PrintWindow(window, memory, 3), "PrintWindow");
        GdiFlush();
        Marshal.Copy(bits, bgrx, 0, bgrx.Length);
        SelectObject(memory, previous);
        DeleteObject(bitmap);
        DeleteDC(memory);
        ReleaseDC(IntPtr.Zero, screen);

        byte[] header = Encoding.ASCII.GetBytes("P6\n" + width + " " + height + "\n255\n");
        byte[] ppm = new byte[header.Length + width * height * 3];
        header.CopyTo(ppm, 0);
        for (int from = 0, to = header.Length; from < bgrx.Length; from += 4, to += 3)
        {
            ppm[to] = bgrx[from + 2];
            ppm[to + 1] = bgrx[from + 1];
            ppm[to + 2] = bgrx[from];
        }
        File.WriteAllBytes(path, ppm);
    }
}
'@
    if ($Capture -ne "") {
        [E2eWindow]::Capture($Window, $Capture)
    } elseif ($Repeat -ne 0) {
        [E2eWindow]::Repeat($Window, $Repeat)
    } else {
        [E2eWindow]::Resize($Window, $Width, $Height)
    }
    exit 0
}

# Where the run happens: a session without a compositor shows no Direct3D
# frame, so its captures are worthless.
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class E2eDesktop
{
    [DllImport("user32.dll")] static extern IntPtr GetProcessWindowStation();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool GetUserObjectInformationW(IntPtr obj, int index, StringBuilder text, uint bytes, out uint needed);
    [DllImport("user32.dll")] static extern int GetSystemMetrics(int index);
    [DllImport("dwmapi.dll")] static extern int DwmIsCompositionEnabled(out bool enabled);
    [DllImport("dwmapi.dll")] static extern int DwmFlush();

    public static string Describe()
    {
        StringBuilder station = new StringBuilder(128);
        uint needed;
        GetUserObjectInformationW(GetProcessWindowStation(), 2, station, 256, out needed); // UOI_NAME
        bool enabled;
        int asked = DwmIsCompositionEnabled(out enabled);
        return String.Format("station {0} screen {1}x{2} composition {3} (0x{4:x8}) DwmFlush 0x{5:x8}",
            station, GetSystemMetrics(0), GetSystemMetrics(1), enabled, asked, DwmFlush());
    }
}
'@
$session = [System.Diagnostics.Process]::GetCurrentProcess().SessionId
Write-Host "e2e-windows: session $session $([E2eDesktop]::Describe())"
Get-Process -Name dwm, explorer, winlogon, LogonUI -ErrorAction SilentlyContinue |
    ForEach-Object { Write-Host "e2e-windows: $($_.ProcessName) in session $($_.SessionId)" }

if ($Update) {
    $env:DRAW_UPDATE_SNAPSHOTS = "1"
}
# The harness picks the case: a libtest filter would look for a test.
$env:DRAW_E2E_CASE = $Case

cargo build --release --bin draw
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$testArgs = @("test", "--release", "--test", "e2e_windows", "e2e_windows_every_case", "--", "--ignored", "--nocapture", "--test-threads=1")
cargo @testArgs
exit $LASTEXITCODE
