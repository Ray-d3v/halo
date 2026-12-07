use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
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

/// Captures the full monitor containing the cursor (Per-Monitor DPI v2 aware, physical pixels),
/// saves PNG to `out_path`, and copies the image to the clipboard.
pub fn capture_fullscreen(out_path: &Path) -> Option<PathBuf> {
    let escaped = out_path.to_string_lossy().replace('\'', "''");
    let script = format!(
        r#"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Windows.Forms;

public class HaloCapFull {{
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr value);
    [DllImport("user32.dll")] static extern IntPtr MonitorFromPoint(POINT pt, uint dwFlags);
    [DllImport("user32.dll", CharSet=CharSet.Auto)] static extern bool GetMonitorInfo(IntPtr hMonitor, ref MONITORINFO lpmi);
    [StructLayout(LayoutKind.Sequential)] struct POINT {{ public int X; public int Y; }}
    [StructLayout(LayoutKind.Sequential)] struct RECT {{ public int Left, Top, Right, Bottom; }}
    [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Auto)]
    struct MONITORINFO {{ public int cbSize; public RECT rcMonitor; public RECT rcWork; public uint dwFlags; }}

    public static bool Run(string outPath) {{
        try {{ SetProcessDpiAwarenessContext(new IntPtr(-4)); }} catch {{}}
        var cur = Cursor.Position;
        var mon = MonitorFromPoint(new POINT {{ X = cur.X, Y = cur.Y }}, 2);
        var mi = new MONITORINFO {{ cbSize = Marshal.SizeOf(typeof(MONITORINFO)) }};
        int x, y, w, h;
        if (GetMonitorInfo(mon, ref mi)) {{
            x = mi.rcMonitor.Left; y = mi.rcMonitor.Top;
            w = mi.rcMonitor.Right - mi.rcMonitor.Left;
            h = mi.rcMonitor.Bottom - mi.rcMonitor.Top;
        }} else {{
            var vs = SystemInformation.VirtualScreen;
            x = vs.Left; y = vs.Top; w = vs.Width; h = vs.Height;
        }}
        if (w <= 0 || h <= 0) return false;
        using (var bmp = new Bitmap(w, h, PixelFormat.Format32bppArgb)) {{
            using (var g = Graphics.FromImage(bmp)) {{
                g.CopyFromScreen(x, y, 0, 0, new Size(w, h), CopyPixelOperation.SourceCopy);
            }}
            bmp.Save(outPath, ImageFormat.Png);
            Clipboard.SetImage(bmp);
        }}
        return true;
    }}
}}
"@ -ReferencedAssemblies System.Windows.Forms, System.Drawing
if ([HaloCapFull]::Run('{escaped}')) {{ Write-Output 'OK' }}
"#
    );
    let res = run_powershell(&script)?;
    if res.contains("OK") && out_path.exists() {
        Some(out_path.to_path_buf())
    } else {
        None
    }
}

/// Custom lightweight Per-Monitor DPI v2 region screenshot overlay (no ms-screenclip).
/// Freezes the entire virtual screen, lets the user drag a selection rectangle,
/// saves PNG to `out_path` and copies it to the clipboard. Esc or Right-Click cancels.
pub fn capture_region(out_path: &Path) -> Option<PathBuf> {
    let escaped = out_path.to_string_lossy().replace('\'', "''");
    let script = format!(
        r#"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Windows.Forms;

public class HaloRegionForm : Form {{
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr value);
    [DllImport("user32.dll")] static extern int GetSystemMetrics(int nIndex);

    private Bitmap screenBmp;
    private Point startPt;
    private Point currPt;
    private bool dragging;
    public Rectangle Selection {{ get; private set; }}

    public HaloRegionForm(Bitmap bmp, int left, int top, int width, int height) {{
        this.screenBmp = bmp;
        this.FormBorderStyle = FormBorderStyle.None;
        this.StartPosition = FormStartPosition.Manual;
        this.Location = new Point(left, top);
        this.Size = new Size(width, height);
        this.TopMost = true;
        this.ShowInTaskbar = false;
        this.DoubleBuffered = true;
        this.Cursor = Cursors.Cross;
        this.KeyPreview = true;
        this.Selection = Rectangle.Empty;

        this.KeyDown += (s, e) => {{
            if (e.KeyCode == Keys.Escape) {{
                this.Selection = Rectangle.Empty;
                this.DialogResult = DialogResult.Cancel;
                this.Close();
            }}
        }};
        this.MouseDown += (s, e) => {{
            if (e.Button == MouseButtons.Right) {{
                this.Selection = Rectangle.Empty;
                this.DialogResult = DialogResult.Cancel;
                this.Close();
                return;
            }}
            if (e.Button == MouseButtons.Left) {{
                dragging = true;
                startPt = e.Location;
                currPt = e.Location;
                this.Invalidate();
            }}
        }};
        this.MouseMove += (s, e) => {{
            if (dragging) {{
                currPt = e.Location;
                this.Invalidate();
            }}
        }};
        this.MouseUp += (s, e) => {{
            if (dragging && e.Button == MouseButtons.Left) {{
                dragging = false;
                currPt = e.Location;
                var rect = MakeRect(startPt, currPt);
                if (rect.Width >= 4 && rect.Height >= 4) {{
                    this.Selection = rect;
                    this.DialogResult = DialogResult.OK;
                }} else {{
                    this.DialogResult = DialogResult.Cancel;
                }}
                this.Close();
            }}
        }};
    }}

    private static Rectangle MakeRect(Point a, Point b) {{
        int x = Math.Min(a.X, b.X);
        int y = Math.Min(a.Y, b.Y);
        int w = Math.Abs(a.X - b.X);
        int h = Math.Abs(a.Y - b.Y);
        return new Rectangle(x, y, w, h);
    }}

    protected override void OnPaint(PaintEventArgs e) {{
        var g = e.Graphics;
        g.DrawImageUnscaled(screenBmp, 0, 0);
        using (var veil = new SolidBrush(Color.FromArgb(115, 10, 14, 22))) {{
            if (!dragging) {{
                g.FillRectangle(veil, this.ClientRectangle);
                return;
            }}
            var r = MakeRect(startPt, currPt);
            using (var reg = new Region(this.ClientRectangle)) {{
                reg.Exclude(r);
                g.FillRegion(veil, reg);
            }}
            if (r.Width > 0 && r.Height > 0) {{
                using (var pen = new Pen(Color.FromArgb(240, 59, 130, 246), 2f)) {{
                    g.DrawRectangle(pen, r);
                }}
            }}
        }}
    }}

    public static bool Run(string outPath) {{
        try {{ SetProcessDpiAwarenessContext(new IntPtr(-4)); }} catch {{}}
        int vx = GetSystemMetrics(76);
        int vy = GetSystemMetrics(77);
        int vw = GetSystemMetrics(78);
        int vh = GetSystemMetrics(79);
        if (vw <= 0 || vh <= 0) return false;

        using (var full = new Bitmap(vw, vh, PixelFormat.Format32bppArgb)) {{
            using (var g = Graphics.FromImage(full)) {{
                g.CopyFromScreen(vx, vy, 0, 0, new Size(vw, vh), CopyPixelOperation.SourceCopy);
            }}
            using (var form = new HaloRegionForm(full, vx, vy, vw, vh)) {{
                var res = form.ShowDialog();
                if (res != DialogResult.OK || form.Selection.Width < 4 || form.Selection.Height < 4) {{
                    return false;
                }}
                var sel = Rectangle.Intersect(form.Selection, new Rectangle(0, 0, vw, vh));
                if (sel.Width < 4 || sel.Height < 4) return false;
                using (var crop = full.Clone(sel, PixelFormat.Format32bppArgb)) {{
                    crop.Save(outPath, ImageFormat.Png);
                    Clipboard.SetImage(crop);
                }}
                return true;
            }}
        }}
    }}
}}
"@ -ReferencedAssemblies System.Windows.Forms, System.Drawing
if ([HaloRegionForm]::Run('{escaped}')) {{ Write-Output 'OK' }}
"#
    );
    let res = run_powershell(&script)?;
    if res.contains("OK") && out_path.exists() {
        Some(out_path.to_path_buf())
    } else {
        None
    }
}

/// Copies `text` to the Windows clipboard and sends Ctrl+V into the active target window.
/// Call `handle.hide()` immediately before invoking this so focus returns to the user's text box.
pub fn paste_text_into_active_window(text: &str) {
    let encoded = text.replace('\'', "''");
    let script = format!(
        r#"
Add-Type -AssemblyName System.Windows.Forms
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class HaloPaste {{
    [DllImport("user32.dll")] public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, UIntPtr dwExtraInfo);
    public static void SendCtrlV() {{
        const byte VK_CONTROL = 0x11;
        const byte VK_V = 0x56;
        const uint KEYEVENTF_KEYUP = 0x0002;
        keybd_event(VK_CONTROL, 0, 0, UIntPtr.Zero);
        keybd_event(VK_V, 0, 0, UIntPtr.Zero);
        keybd_event(VK_V, 0, KEYEVENTF_KEYUP, UIntPtr.Zero);
        keybd_event(VK_CONTROL, 0, KEYEVENTF_KEYUP, UIntPtr.Zero);
    }}
}}
"@
[System.Windows.Forms.Clipboard]::SetText('{encoded}')
Start-Sleep -Milliseconds 70
[HaloPaste]::SendCtrlV()
"#
    );
    let _ = run_powershell(&script);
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

/// Samples the pixel color under the current cursor (Per-Monitor DPI aware) and returns `#RRGGBB`.
pub fn pick_cursor_color() -> Option<String> {
    let script = r##"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class HaloDpi { [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr v); }
"@
try { [HaloDpi]::SetProcessDpiAwarenessContext([IntPtr](-4)) | Out-Null } catch {}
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseSignal {
    Toggle,
    ClickOutside,
    Moved { x: i32, y: i32, w: i32, h: i32 },
}

/// Lightweight background mouse watcher (no global OS hook, zero input lag).
/// - Emits `Toggle` on Middle/Side hold (>= 220ms) or Right+Left rocker, positioning ring at cursor.
/// - Emits `ClickOutside` when Halo is visible and the user clicks outside the Halo window bounds.
pub struct MouseWatcher {
    child: Option<Child>,
}

impl MouseWatcher {
    pub fn start(
        enabled: Arc<AtomicBool>,
        on_signal: impl Fn(MouseSignal) + Send + 'static,
    ) -> Option<Self> {
        let script = r#"
Add-Type -AssemblyName System.Windows.Forms
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class HaloMouse {
    [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr value);
    [DllImport("user32.dll")] public static extern short GetAsyncKeyState(int vKey);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string lpClassName, string lpWindowName);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hWnd, IntPtr hWndInsertAfter, int X, int Y, int cx, int cy, uint uFlags);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left; public int Top; public int Right; public int Bottom; }

    public static bool IsDown(int vk) { return (GetAsyncKeyState(vk) & 0x8000) != 0; }

    public static void FixDpiDriftIfNeeded() {
        IntPtr h = FindWindow(null, "Halo");
        if (h == IntPtr.Zero || !IsWindowVisible(h)) return;
        RECT r;
        if (!GetWindowRect(h, out r)) return;
        uint dpi = 96;
        try { dpi = GetDpiForWindow(h); } catch {}
        if (dpi < 72 || dpi > 480) dpi = 96;
        int wantW = (int)Math.Round(584.0 * dpi / 96.0);
        int wantH = (int)Math.Round(336.0 * dpi / 96.0);
        int curW = r.Right - r.Left;
        int curH = r.Bottom - r.Top;
        if (Math.Abs(curW - wantW) > 4 || Math.Abs(curH - wantH) > 4) {
            SetWindowPos(h, IntPtr.Zero, 0, 0, wantW, wantH, 0x0002 | 0x0004 | 0x0010);
        }
    }

    public static bool IsOutsideVisibleHalo(int cx, int cy) {
        IntPtr h = FindWindow(null, "Halo");
        if (h == IntPtr.Zero || !IsWindowVisible(h)) return false;
        RECT r;
        if (!GetWindowRect(h, out r)) return false;
        return (cx < r.Left || cx > r.Right || cy < r.Top || cy > r.Bottom);
    }

    public static string GetVisibleHaloRect() {
        IntPtr h = FindWindow(null, "Halo");
        if (h == IntPtr.Zero || !IsWindowVisible(h)) return "";
        RECT r;
        if (!GetWindowRect(h, out r)) return "";
        int w = r.Right - r.Left;
        int hh = r.Bottom - r.Top;
        if (w <= 50 || hh <= 50) return "";
        return r.Left + "|" + r.Top + "|" + w + "|" + hh;
    }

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
try { [HaloMouse]::SetProcessDpiAwarenessContext([IntPtr](-4)) | Out-Null } catch {}

$holdTicks = 0
$latched = $false
$rockerLatched = $false
$prevL = $false
$prevR = $false
$lastRect = ""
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
            if ($holdTicks -ge 6) {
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
    } elseif (($l -and -not $prevL) -or ($r -and -not $prevR)) {
        if (-not ($l -and $r)) {
            $pos = [System.Windows.Forms.Cursor]::Position
            if ([HaloMouse]::IsOutsideVisibleHalo($pos.X, $pos.Y)) {
                [Console]::Out.WriteLine("OUTSIDE")
                [Console]::Out.Flush()
            }
        }
    }

    $curRect = [HaloMouse]::GetVisibleHaloRect()
    if ($curRect -ne "" -and $curRect -ne $lastRect) {
        $lastRect = $curRect
        [Console]::Out.WriteLine("MOVED|" + $curRect)
        [Console]::Out.Flush()
    } elseif ($curRect -eq "") {
        $lastRect = ""
    }

    $prevL = $l
    $prevR = $r
    Start-Sleep -Milliseconds 16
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
                let t = line.trim();
                if t == "TOGGLE" && enabled_reader.load(Ordering::Relaxed) {
                    on_signal(MouseSignal::Toggle);
                } else if t == "OUTSIDE" {
                    on_signal(MouseSignal::ClickOutside);
                } else if let Some(rest) = t.strip_prefix("MOVED|") {
                    let mut p = rest.split('|');
                    if let (Some(x), Some(y), Some(w), Some(h)) = (
                        p.next().and_then(|v| v.parse::<i32>().ok()),
                        p.next().and_then(|v| v.parse::<i32>().ok()),
                        p.next().and_then(|v| v.parse::<i32>().ok()),
                        p.next().and_then(|v| v.parse::<i32>().ok()),
                    ) {
                        on_signal(MouseSignal::Moved { x, y, w, h });
                    }
                }
            }
        });

        Some(Self { child: Some(child) })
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


#[derive(Clone)]
pub struct DesktopSnapshot {
    pub x: i32,
    pub y: i32,
    pub phys_w: i32,
    pub phys_h: i32,
    pub buf_w: usize,
    pub buf_h: usize,
    pub win_x: i32,
    pub win_y: i32,
    pub win_w: i32,
    pub win_h: i32,
    pub bgra: Vec<u8>,
}

struct BackdropWorker {
    _child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

static BACKDROP_WORKER: OnceLock<Mutex<Option<BackdropWorker>>> = OnceLock::new();

fn start_backdrop_worker() -> Option<BackdropWorker> {
    let script = r#"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows.Forms;

public class HaloBackdrop {
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr value);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr FindWindow(string lpClassName, string lpWindowName);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);
    [StructLayout(LayoutKind.Sequential)] struct RECT { public int Left, Top, Right, Bottom; }

    static Bitmap fullBmp;
    static Bitmap halfBmp;
    static byte[] bgraBuf;

    public static void Init() {
        try { SetProcessDpiAwarenessContext(new IntPtr(-4)); } catch {}
    }

    public static string CaptureMonitor(string outFile) {
        IntPtr h = FindWindow(null, "Halo");
        int wx, wy, ww, wh;
        RECT r;
        if (h != IntPtr.Zero && GetWindowRect(h, out r) && (r.Right - r.Left) > 50 && (r.Bottom - r.Top) > 50) {
            wx = r.Left; wy = r.Top; ww = r.Right - r.Left; wh = r.Bottom - r.Top;
        } else {
            var pos = Cursor.Position;
            ww = 584; wh = 336;
            wx = pos.X - (int)(ww * 0.753);
            wy = pos.Y - wh / 2;
        }
        var scr = SystemInformation.VirtualScreen;
        int mw = scr.Width;
        int mh = scr.Height;
        int hw = Math.Max(1, mw / 2);
        int hh = Math.Max(1, mh / 2);
        int bytes = hw * hh * 4;
        if (fullBmp == null || fullBmp.Width != mw || fullBmp.Height != mh) {
            if (fullBmp != null) fullBmp.Dispose();
            if (halfBmp != null) halfBmp.Dispose();
            fullBmp = new Bitmap(mw, mh, PixelFormat.Format32bppArgb);
            halfBmp = new Bitmap(hw, hh, PixelFormat.Format32bppArgb);
            bgraBuf = new byte[bytes];
        }
        using (var g = Graphics.FromImage(fullBmp)) {
            g.CopyFromScreen(scr.Left, scr.Top, 0, 0, new Size(mw, mh), CopyPixelOperation.SourceCopy);
        }
        using (var g2 = Graphics.FromImage(halfBmp)) {
            g2.InterpolationMode = InterpolationMode.Low;
            g2.CompositingQuality = CompositingQuality.HighSpeed;
            g2.DrawImage(fullBmp, 0, 0, hw, hh);
        }
        var rect = new Rectangle(0, 0, hw, hh);
        var data = halfBmp.LockBits(rect, ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
        Marshal.Copy(data.Scan0, bgraBuf, 0, bytes);
        halfBmp.UnlockBits(data);
        File.WriteAllBytes(outFile, bgraBuf);
        return "OK|" + scr.Left + "|" + scr.Top + "|" + mw + "|" + mh + "|" + hw + "|" + hh + "|" + wx + "|" + wy + "|" + ww + "|" + wh;
    }
}
"@ -ReferencedAssemblies System.Windows.Forms, System.Drawing
[HaloBackdrop]::Init()
[Console]::Out.WriteLine("READY")
[Console]::Out.Flush()
while ($true) {
    $line = [Console]::In.ReadLine()
    if ($null -eq $line -or $line -eq "QUIT") { break }
    try {
        [Console]::Out.WriteLine([HaloBackdrop]::CaptureMonitor($line))
    } catch {
        [Console]::Out.WriteLine("ERR")
    }
    [Console]::Out.Flush()
}
"#;
    let mut cmd = Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-STA",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        script,
    ])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd.spawn().ok()?;
    let stdin = child.stdin.take()?;
    let mut stdout = BufReader::new(child.stdout.take()?);
    let mut ready = String::new();
    if stdout.read_line(&mut ready).ok()? == 0 || !ready.contains("READY") {
        let _ = child.kill();
        return None;
    }
    Some(BackdropWorker {
        _child: child,
        stdin,
        stdout,
    })
}

/// Pre-warms the persistent backdrop capture worker in the background on startup
/// so the very first summon captures in ~20ms instead of compiling C# on demand.
pub fn prewarm_backdrop_capturer() {
    let lock = BACKDROP_WORKER.get_or_init(|| Mutex::new(None));
    if let Ok(mut guard) = lock.lock() {
        if guard.is_none() {
            *guard = start_backdrop_worker();
        }
    }
}

/// Cleanly terminates the persistent backdrop capture worker on app exit.
pub fn shutdown_backdrop_capturer() {
    if let Some(lock) = BACKDROP_WORKER.get() {
        if let Ok(mut guard) = lock.lock() {
            if let Some(mut w) = guard.take() {
                let _ = w.stdin.write_all(b"QUIT\n");
                let _ = w.stdin.flush();
                let _ = w._child.kill();
                let _ = w._child.wait();
            }
        }
    }
}

/// Captures the full monitor behind Halo (Per-Monitor DPI v2 aware) in ~20ms via the warm worker
/// so dragging Halo anywhere on screen updates real background refraction in ~1ms with zero flicker.
pub fn capture_desktop_snapshot() -> Option<DesktopSnapshot> {
    let tmp = std::env::temp_dir().join(format!("halo-mon-{}.raw", std::process::id()));
    let lock = BACKDROP_WORKER.get_or_init(|| Mutex::new(None));
    let mut guard = lock.lock().ok()?;
    if guard.is_none() {
        *guard = start_backdrop_worker();
    }
    let worker = guard.as_mut()?;
    let req = format!("{}\n", tmp.to_string_lossy());
    if worker.stdin.write_all(req.as_bytes()).is_err() || worker.stdin.flush().is_err() {
        *guard = None;
        return None;
    }
    let mut resp = String::new();
    if worker.stdout.read_line(&mut resp).is_err() {
        *guard = None;
        return None;
    }
    let rest = resp.trim().strip_prefix("OK|")?;
    let mut p = rest.split('|');
    let x = p.next()?.parse::<i32>().ok()?;
    let y = p.next()?.parse::<i32>().ok()?;
    let phys_w = p.next()?.parse::<i32>().ok()?;
    let phys_h = p.next()?.parse::<i32>().ok()?;
    let buf_w = p.next()?.parse::<usize>().ok()?;
    let buf_h = p.next()?.parse::<usize>().ok()?;
    let win_x = p.next()?.parse::<i32>().ok()?;
    let win_y = p.next()?.parse::<i32>().ok()?;
    let win_w = p.next()?.parse::<i32>().ok()?;
    let win_h = p.next()?.parse::<i32>().ok()?;
    let bgra = std::fs::read(&tmp).ok()?;
    if bgra.len() == buf_w * buf_h * 4 {
        Some(DesktopSnapshot {
            x,
            y,
            phys_w,
            phys_h,
            buf_w,
            buf_h,
            win_x,
            win_y,
            win_w,
            win_h,
            bgra,
        })
    } else {
        None
    }
}
