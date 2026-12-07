use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn run_powershell(script: &str) -> Option<String> {
    let mut cmd = Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-STA",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        script,
    ]);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// Captures the primary virtual screen to `out_path` (PNG) and copies it to the clipboard.
pub fn capture_fullscreen(out_path: &Path) -> Option<PathBuf> {
    let escaped = out_path.to_string_lossy().replace('\'', "''");
    let script = format!(
        r#"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$bounds = [System.Windows.Forms.SystemInformation]::VirtualScreen
$bmp = New-Object System.Drawing.Bitmap($bounds.Width, $bounds.Height)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen($bounds.Left, $bounds.Top, 0, 0, $bmp.Size)
$bmp.Save('{escaped}', [System.Drawing.Imaging.ImageFormat]::Png)
[System.Windows.Forms.Clipboard]::SetImage($bmp)
$g.Dispose()
$bmp.Dispose()
Write-Output 'OK'
"#
    );
    let res = run_powershell(&script)?;
    if res.contains("OK") && out_path.exists() {
        Some(out_path.to_path_buf())
    } else {
        None
    }
}

/// Launches Windows native screen snip (`ms-screenclip:`) and saves the captured clipboard image.
pub fn capture_region(out_path: &Path) -> Option<PathBuf> {
    let escaped = out_path.to_string_lossy().replace('\'', "''");
    let script = format!(
        r#"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[System.Windows.Forms.Clipboard]::Clear()
Start-Process 'ms-screenclip:'
for ($i = 0; $i -lt 80; $i++) {{
    Start-Sleep -Milliseconds 250
    if ([System.Windows.Forms.Clipboard]::ContainsImage()) {{
        $img = [System.Windows.Forms.Clipboard]::GetImage()
        if ($null -ne $img) {{
            $img.Save('{escaped}', [System.Drawing.Imaging.ImageFormat]::Png)
            $img.Dispose()
            Write-Output 'OK'
            break
        }}
    }}
}}
"#
    );
    let res = run_powershell(&script)?;
    if res.contains("OK") && out_path.exists() {
        Some(out_path.to_path_buf())
    } else {
        None
    }
}

/// Runs Windows native offline WinRT OCR on the current clipboard image.
pub fn ocr_clipboard_image() -> Option<String> {
    let script = r#"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
if (-not [System.Windows.Forms.Clipboard]::ContainsImage()) { exit 1 }
$img = [System.Windows.Forms.Clipboard]::GetImage()
$tmp = [System.IO.Path]::Combine([System.IO.Path]::GetTempPath(), "halo-ocr-" + [Guid]::NewGuid().ToString("N") + ".png")
$img.Save($tmp, [System.Drawing.Imaging.ImageFormat]::Png)
$img.Dispose()
try {
    Add-Type -AssemblyName System.Runtime.WindowsRuntime
    $asTaskGeneric = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
        $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
    })[0]
    function Await($op, $resultType) {
        $task = $asTaskGeneric.MakeGenericMethod($resultType).Invoke($null, @($op))
        $task.Wait(-1) | Out-Null
        $task.Result
    }
    [Windows.Storage.StorageFile, Windows.Storage, ContentType=WindowsRuntime] | Out-Null
    [Windows.Graphics.Imaging.BitmapDecoder, Windows.Graphics.Imaging, ContentType=WindowsRuntime] | Out-Null
    [Windows.Media.Ocr.OcrEngine, Windows.Media.Ocr, ContentType=WindowsRuntime] | Out-Null
    $file = Await ([Windows.Storage.StorageFile]::GetFileFromPathAsync($tmp)) ([Windows.Storage.StorageFile])
    $stream = Await ($file.OpenAsync([Windows.Storage.FileAccessMode]::Read)) ([Windows.Storage.Streams.IRandomAccessStream])
    $decoder = Await ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)) ([Windows.Graphics.Imaging.BitmapDecoder])
    $bitmap = Await ($decoder.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap])
    $engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages()
    if ($null -eq $engine) { exit 2 }
    $result = Await ($engine.RecognizeAsync($bitmap)) ([Windows.Media.Ocr.OcrResult])
    Write-Output $result.Text
} finally {
    Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
}
"#;
    let text = run_powershell(script)?;
    if text.is_empty() { None } else { Some(text) }
}

/// Toggles Always-on-Top for the top-most non-Halo visible window in Z-order.
pub fn toggle_previous_window_topmost() -> Option<bool> {
    let script = r#"
Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public class HaloWin {
    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern int GetWindowTextLength(IntPtr hWnd);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr hWnd, StringBuilder lpString, int nMaxCount);
    [DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr hWnd, int nIndex);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hWnd, IntPtr hWndInsertAfter, int X, int Y, int cx, int cy, uint uFlags);
    public static int ToggleNext() {
        IntPtr target = IntPtr.Zero;
        EnumWindows((h, l) => {
            if (!IsWindowVisible(h)) return true;
            int len = GetWindowTextLength(h);
            if (len == 0) return true;
            var sb = new StringBuilder(len + 1);
            GetWindowText(h, sb, sb.Capacity);
            string title = sb.ToString();
            if (title == "Halo" || title == "Program Manager") return true;
            target = h;
            return false;
        }, IntPtr.Zero);
        if (target == IntPtr.Zero) return -1;
        int ex = GetWindowLong(target, -20);
        bool isTop = (ex & 0x00000008) != 0;
        IntPtr after = isTop ? new IntPtr(-2) : new IntPtr(-1);
        SetWindowPos(target, after, 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010);
        return isTop ? 0 : 1;
    }
}
"@
Write-Output ([HaloWin]::ToggleNext())
"#;
    match run_powershell(script)?.as_str() {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

/// Samples the pixel color under the current cursor and returns `#RRGGBB`.
pub fn pick_cursor_color() -> Option<String> {
    let script = r##"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$pos = [System.Windows.Forms.Cursor]::Position
$bmp = New-Object System.Drawing.Bitmap(1, 1)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen($pos.X, $pos.Y, 0, 0, (New-Object System.Drawing.Size(1, 1)))
$c = $bmp.GetPixel(0, 0)
$g.Dispose()
$bmp.Dispose()
Write-Output ("#{0:X2}{1:X2}{2:X2}" -f $c.R, $c.G, $c.B)
"##;
    let hex = run_powershell(script)?;
    if hex.starts_with('#') && hex.len() == 7 {
        Some(hex)
    } else {
        None
    }
}


/// Lightweight background mouse trigger watcher (no global OS hook, zero input lag).
/// Triggers on:
/// - Middle button (wheel click) held >= 220ms
/// - Side button (XButton1 / XButton2) held >= 220ms
/// - Right button held + Left click (rocker gesture)
/// Also repositions the Halo window so the radial ring center appears right under the cursor.
pub struct MouseWatcher {
    child: Option<Child>,
    enabled: Arc<AtomicBool>,
}

impl MouseWatcher {
    pub fn start(
        enabled: Arc<AtomicBool>,
        on_trigger: impl Fn() + Send + 'static,
    ) -> Option<Self> {
        let script = r#"
Add-Type -AssemblyName System.Windows.Forms
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class HaloMouse {
    [DllImport("user32.dll")] public static extern short GetAsyncKeyState(int vKey);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string lpClassName, string lpWindowName);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hWnd, IntPtr hWndInsertAfter, int X, int Y, int cx, int cy, uint uFlags);
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left; public int Top; public int Right; public int Bottom; }

    public static bool IsDown(int vk) { return (GetAsyncKeyState(vk) & 0x8000) != 0; }

    public static void MoveToCursor(int cx, int cy, int waLeft, int waTop, int waRight, int waBottom) {
        IntPtr h = FindWindow(null, "Halo");
        if (h == IntPtr.Zero) return;
        RECT r;
        if (!GetWindowRect(h, out r)) return;
        int w = r.Right - r.Left;
        int hh = r.Bottom - r.Top;
        if (w <= 0 || hh <= 0) return;
        int ringOffX = (int)(w * 0.753);
        int ringOffY = hh / 2;
        int x = cx - ringOffX;
        int y = cy - ringOffY;
        if (x < waLeft) x = waLeft;
        if (y < waTop) y = waTop;
        if (x + w > waRight) x = waRight - w;
        if (y + hh > waBottom) y = waBottom - hh;
        SetWindowPos(h, new IntPtr(-1), x, y, 0, 0, 0x0001 | 0x0010);
    }
}
"@

$holdTicks = 0
$latched = $false
$rockerLatched = $false
while ($true) {
    $m = [HaloMouse]::IsDown(0x04)
    $x1 = [HaloMouse]::IsDown(0x05)
    $x2 = [HaloMouse]::IsDown(0x06)
    $l = [HaloMouse]::IsDown(0x01)
    $r = [HaloMouse]::IsDown(0x02)

    $fired = $false
    if ($m -or $x1 -or $x2) {
        if (-not $latched) {
            $holdTicks++
            if ($holdTicks -ge 8) {
                $latched = $true
                $fired = $true
            }
        }
    } else {
        $holdTicks = 0
        $latched = $false
    }

    if ($r -and $l) {
        if (-not $rockerLatched) {
            $rockerLatched = $true
            $fired = $true
        }
    } else {
        $rockerLatched = $false
    }

    if ($fired) {
        $pos = [System.Windows.Forms.Cursor]::Position
        $wa = [System.Windows.Forms.Screen]::FromPoint($pos).WorkingArea
        [HaloMouse]::MoveToCursor($pos.X, $pos.Y, $wa.Left, $wa.Top, $wa.Right, $wa.Bottom)
        [Console]::Out.WriteLine("TOGGLE")
        [Console]::Out.Flush()
    }
    Start-Sleep -Milliseconds 28
}
"#;

        let mut cmd = Command::new("powershell.exe");
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
        #[cfg(target_os = "windows")]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let mut child = cmd.spawn().ok()?;
        let stdout = child.stdout.take()?;
        let enabled_reader = enabled.clone();

        std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                if line.trim() == "TOGGLE" && enabled_reader.load(Ordering::Relaxed) {
                    on_trigger();
                }
            }
        });

        Some(Self {
            child: Some(child),
            enabled,
        })
    }

    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Relaxed);
    }
}

impl Drop for MouseWatcher {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}
