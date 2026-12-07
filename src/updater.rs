use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const REPO: &str = "Ray-d3v/halo";
const ASSET_NAME: &str = "halo-portable-win64.exe";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: String,
    pub download_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheck {
    Available(ReleaseInfo),
    UpToDate,
    Failed,
}

fn parse_semver(tag: &str) -> Option<(u64, u64, u64)> {
    let clean = tag.trim().trim_start_matches(['v', 'V']);
    let core = clean.split('-').next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

/// Queries GitHub Releases API for the latest release and reports Available / UpToDate / Failed.
pub fn check_latest_release() -> UpdateCheck {
    let script = format!(
        r#"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$headers = @{{ 'User-Agent' = 'halo-updater'; 'Accept' = 'application/vnd.github+json' }}
$rel = Invoke-RestMethod -Uri 'https://api.github.com/repos/{REPO}/releases/latest' -Headers $headers -TimeoutSec 12
if ($null -eq $rel) {{ exit 1 }}
$asset = $rel.assets | Where-Object {{ $_.name -eq '{ASSET_NAME}' }} | Select-Object -First 1
if ($null -eq $asset) {{ exit 2 }}
Write-Output ($rel.tag_name + '|' + $asset.browser_download_url)
"#
    );

    let mut cmd = Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        &script,
    ]);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let Ok(out) = cmd.output() else {
        return UpdateCheck::Failed;
    };
    if !out.status.success() {
        return UpdateCheck::Failed;
    }
    let line = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    let Some((tag, url)) = line.split_once('|') else {
        return UpdateCheck::Failed;
    };
    if is_newer(CURRENT_VERSION, tag) {
        UpdateCheck::Available(ReleaseInfo {
            version: tag.trim().to_owned(),
            download_url: url.trim().to_owned(),
        })
    } else {
        UpdateCheck::UpToDate
    }
}

/// Downloads the release binary while streaming real-time progress (0..=100),
/// then spawns a detached helper that replaces the running exe and restarts Halo with `--updated`.
pub fn download_and_spawn_swap(
    download_url: &str,
    mut on_progress: impl FnMut(u8),
) -> Result<(), String> {
    let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_str = current_exe.to_string_lossy().replace('\'', "''");
    let url_str = download_url.replace('\'', "''");
    let pid = std::process::id();

    let staging = std::env::temp_dir().join(format!("halo-update-{pid}.exe"));
    let staging_str = staging.to_string_lossy().replace('\'', "''");

    let dl_script = format!(
        r#"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$req = [System.Net.HttpWebRequest]::Create('{url_str}')
$req.UserAgent = 'halo-updater'
$req.AllowAutoRedirect = $true
$req.Timeout = 30000
$resp = $req.GetResponse()
$total = $resp.ContentLength
$inStream = $resp.GetResponseStream()
$outStream = [System.IO.File]::Create('{staging_str}')
$buf = New-Object byte[] 65536
$readTotal = [long]0
$lastPct = -1
try {{
    while (($n = $inStream.Read($buf, 0, $buf.Length)) -gt 0) {{
        $outStream.Write($buf, 0, $n)
        $readTotal += $n
        if ($total -gt 0) {{
            $pct = [int][Math]::Floor(($readTotal * 100.0) / $total)
            if ($pct -gt 100) {{ $pct = 100 }}
            if ($pct -ne $lastPct) {{
                $lastPct = $pct
                [Console]::Out.WriteLine("PCT:$pct")
                [Console]::Out.Flush()
            }}
        }}
    }}
}} finally {{
    $outStream.Dispose()
    $inStream.Dispose()
    $resp.Dispose()
}}
if (-not (Test-Path '{staging_str}') -or ((Get-Item '{staging_str}').Length -lt 1048576)) {{ exit 1 }}
[Console]::Out.WriteLine("DOWNLOADED")
[Console]::Out.Flush()
"#
    );

    let mut dl = Command::new("powershell.exe");
    dl.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        &dl_script,
    ])
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    #[cfg(target_os = "windows")]
    dl.creation_flags(CREATE_NO_WINDOW);

    let mut child = dl.spawn().map_err(|e| e.to_string())?;
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let reader = BufReader::new(stdout);
    let mut downloaded = false;
    for line in reader.lines().map_while(Result::ok) {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("PCT:") {
            if let Ok(pct) = rest.parse::<u8>() {
                on_progress(pct.min(100));
            }
        } else if l == "DOWNLOADED" {
            downloaded = true;
            on_progress(100);
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if !status.success() || !downloaded {
        return Err("download failed".into());
    }

    let swap_script = format!(
        r#"
for ($i = 0; $i -lt 60; $i++) {{
    if (-not (Get-Process -Id {pid} -ErrorAction SilentlyContinue)) {{ break }}
    Start-Sleep -Milliseconds 250
}}
Start-Sleep -Milliseconds 250
Move-Item -LiteralPath '{staging_str}' -Destination '{exe_str}' -Force
Start-Process -FilePath '{exe_str}' -ArgumentList '--updated'
"#
    );

    let mut swap = Command::new("powershell.exe");
    swap.args([
        "-NoProfile",
        "-NonInteractive",
        "-WindowStyle",
        "Hidden",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        &swap_script,
    ]);
    #[cfg(target_os = "windows")]
    swap.creation_flags(CREATE_NO_WINDOW);

    swap.spawn().map_err(|e| e.to_string())?;
    Ok(())
}
