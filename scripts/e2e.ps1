# The end-to-end suite on Windows (T204, ADR-T204-1).
#
#   scripts/e2e.ps1          build and run `cargo test --test e2e_windows -- --ignored`
#   scripts/e2e.ps1 -Serve   the input server: one command per stdin line,
#                            answered `ok` or `error <why>` on stdout
#
# Server commands: attach <pid>, move x y (client coordinates),
# down|up left|right|middle, wheel <notches> (positive is up),
# key down|up <vk>, text <text>, resize w h (client size), sleep <ms>, close.
param([switch]$Serve)

$ErrorActionPreference = 'Stop'

if (-not $Serve) {
    $env:DRAW_E2E_WINDOWS = '1'
    cargo test --test e2e_windows -- --ignored --nocapture
    exit $LASTEXITCODE
}

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

public static class DrawInput {
    [StructLayout(LayoutKind.Sequential)]
    public struct MOUSEINPUT { public int dx; public int dy; public uint mouseData; public uint dwFlags; public uint time; public IntPtr dwExtraInfo; }
    [StructLayout(LayoutKind.Sequential)]
    public struct KEYBDINPUT { public ushort wVk; public ushort wScan; public uint dwFlags; public uint time; public IntPtr dwExtraInfo; }
    [StructLayout(LayoutKind.Explicit)]
    public struct INPUTUNION { [FieldOffset(0)] public MOUSEINPUT mi; [FieldOffset(0)] public KEYBDINPUT ki; }
    [StructLayout(LayoutKind.Sequential)]
    public struct INPUT { public uint type; public INPUTUNION u; }
    [StructLayout(LayoutKind.Sequential)]
    public struct POINT { public int X; public int Y; }
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left; public int Top; public int Right; public int Bottom; }

    [DllImport("user32.dll", SetLastError = true)] static extern uint SendInput(uint n, INPUT[] inputs, int size);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hwnd, ref POINT p);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT r);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hwnd, out RECT r);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int w, int h, uint flags);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);

    static void Send(INPUT input) {
        if (SendInput(1, new INPUT[] { input }, Marshal.SizeOf(typeof(INPUT))) != 1) {
            throw new Exception("SendInput failed: " + Marshal.GetLastWin32Error());
        }
    }
    public static void Mouse(uint flags, uint data) {
        INPUT i = new INPUT(); i.type = 0; i.u.mi.dwFlags = flags; i.u.mi.mouseData = data; Send(i);
    }
    public static void Key(ushort vk, bool up) {
        INPUT i = new INPUT(); i.type = 1; i.u.ki.wVk = vk; i.u.ki.dwFlags = up ? 2u : 0u; Send(i);
    }
    public static void Unicode(char c) {
        INPUT i = new INPUT(); i.type = 1; i.u.ki.wScan = c; i.u.ki.dwFlags = 4u; Send(i);
        i.u.ki.dwFlags = 4u | 2u; Send(i);
    }
}
'@

$window = [IntPtr]::Zero
$buttons = @{ left = @(0x2, 0x4); right = @(0x8, 0x10); middle = @(0x20, 0x40) }

function Invoke-Command([string]$line) {
    $words = $line -split ' '
    switch ($words[0]) {
        'attach' {
            $process = Get-Process -Id ([int]$words[1])
            $deadline = (Get-Date).AddSeconds(60)
            while ($process.MainWindowHandle -eq [IntPtr]::Zero) {
                if ((Get-Date) -gt $deadline) { throw "no window for pid $($words[1])" }
                Start-Sleep -Milliseconds 50
                $process.Refresh()
            }
            $script:window = $process.MainWindowHandle
            [void][DrawInput]::SetForegroundWindow($script:window)
        }
        'move' {
            $point = New-Object DrawInput+POINT
            $point.X = [int]$words[1]; $point.Y = [int]$words[2]
            [void][DrawInput]::ClientToScreen($script:window, [ref]$point)
            [void][DrawInput]::SetCursorPos($point.X, $point.Y)
            [DrawInput]::Mouse(0x1, 0)
        }
        'down' { [DrawInput]::Mouse($buttons[$words[1]][0], 0) }
        'up' { [DrawInput]::Mouse($buttons[$words[1]][1], 0) }
        'wheel' { [DrawInput]::Mouse(0x800, [uint32]([int]$words[1] * 120 -band 0xFFFFFFFF)) }
        'key' { [DrawInput]::Key([uint16]$words[2], $words[1] -eq 'up') }
        'text' { foreach ($c in $line.Substring(5).ToCharArray()) { [DrawInput]::Unicode($c) } }
        'resize' {
            $outer = New-Object DrawInput+RECT; $inner = New-Object DrawInput+RECT
            [void][DrawInput]::GetWindowRect($script:window, [ref]$outer)
            [void][DrawInput]::GetClientRect($script:window, [ref]$inner)
            $w = [int]$words[1] + ($outer.Right - $outer.Left) - $inner.Right
            $h = [int]$words[2] + ($outer.Bottom - $outer.Top) - $inner.Bottom
            # SWP_NOMOVE | SWP_NOZORDER
            [void][DrawInput]::SetWindowPos($script:window, [IntPtr]::Zero, 0, 0, $w, $h, 0x6)
        }
        'sleep' { Start-Sleep -Milliseconds ([int]$words[1]) }
        'close' { [void][DrawInput]::PostMessage($script:window, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) }
        default { throw "unknown command: $line" }
    }
}

while ($null -ne ($line = [Console]::In.ReadLine())) {
    try {
        Invoke-Command $line.Trim()
        [Console]::Out.WriteLine('ok')
    } catch {
        [Console]::Out.WriteLine("error $($_.Exception.Message -replace "`r?`n", ' ')")
    }
    [Console]::Out.Flush()
}
