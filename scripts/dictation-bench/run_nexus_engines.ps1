# Run NEXUS's own STT engines (examples/stt_eval.rs) over the owner dictation bench.
#
#   pwsh -File scripts/dictation-bench/run_nexus_engines.ps1 [-Engines groq,groq-large,local] [-BuildOnly]
#
# Contributor profile env from scripts/contributor-cli.mjs configuration(root,{profile:'contributor'}),
# CARGO_TARGET_DIR=A:/nexus-screen-target. The Groq key is read from Windows Credential Manager
# (nexus-apikey-groq.com.nexus.assistant.contributor) straight into this process's GROQ_API_KEY;
# it is never printed or written anywhere. Results: <OutDir>/<engine>.jsonl (+ .peak.json for RAM).
param(
  [string[]]$Engines = @('groq', 'groq-large', 'local'),
  [string]$OutDir = "A:\nexus-bench\results",
  [string]$Dataset = 'eval_set/dictation',   # e.g. eval_set/dictation-hi-te
  [switch]$NoBuild,
  [switch]$BuildOnly
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot\..\..").Path
$cfgJson = node --input-type=module -e "import {configuration} from 'file:///$($root -replace '\\','/')/scripts/contributor-cli.mjs'; const c=configuration(process.argv[1],{profile:'contributor'}); console.log(JSON.stringify({config:c.config, python:c.python}))" $root
$cfg = $cfgJson | ConvertFrom-Json
$env:TAURI_CONFIG = ($cfg.config | ConvertTo-Json -Depth 20 -Compress)
$env:NEXUS_MANAGED_PYTHON = $cfg.python
$env:NEXUS_PROFILE = 'contributor'
$env:NEXUS_REAL_KEYRING = '1'
$env:CARGO_TARGET_DIR = 'A:/nexus-screen-target'

Push-Location "$root\src-tauri"
try {
  if (-not $NoBuild) {
    cargo build --release --features contributor --example stt_eval
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)" }
  }
  if ($BuildOnly) { return }

  Add-Type -Namespace Bench -Name Cred -MemberDefinition @'
[DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
public static extern bool CredReadW(string target, int type, int flags, out IntPtr cred);
[DllImport("advapi32.dll")] public static extern void CredFree(IntPtr cred);
[StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
public struct CREDENTIAL { public int Flags; public int Type; public string TargetName; public string Comment;
  public long LastWritten; public int CredentialBlobSize; public IntPtr CredentialBlob; public int Persist;
  public int AttributeCount; public IntPtr Attributes; public string TargetAlias; public string UserName; }
public static string Read(string target) {
  IntPtr p; if (!CredReadW(target, 1, 0, out p)) return null;
  try { var c = (CREDENTIAL)Marshal.PtrToStructure(p, typeof(CREDENTIAL));
        if (c.CredentialBlobSize == 0) return null;
        return Marshal.PtrToStringUni(c.CredentialBlob, c.CredentialBlobSize / 2); }
  finally { CredFree(p); }
}
'@
  $key = [Bench.Cred]::Read('nexus-apikey-groq.com.nexus.assistant.contributor')
  if ($key) { $env:GROQ_API_KEY = $key; Write-Host "Groq key: found in Credential Manager (not shown)" }
  else { Write-Host "Groq key: NOT found - groq engines will be skipped" }
  Remove-Variable key

  New-Item -ItemType Directory -Force $OutDir | Out-Null
  $exe = 'A:/nexus-screen-target/release/examples/stt_eval.exe'
  foreach ($e in $Engines) {
    if ($e -ne 'local' -and -not $env:GROQ_API_KEY) { continue }
    Write-Host "=== engine $e ==="
    $out = Join-Path $OutDir "$e.jsonl"
    $p = Start-Process -FilePath $exe -PassThru -NoNewWindow -ArgumentList @(
      '--manifest', "$root/$Dataset/manifest.jsonl", '--root', "$root/$Dataset",
      '--engine', $e, '--bias', 'neutral', '--kinds', 'command', '--out', $out)
    $peak = 0; $sidecarPeak = 0
    while (-not $p.HasExited) {
      try { $p.Refresh(); $peak = [Math]::Max($peak, $p.PeakWorkingSet64) } catch {}
      if ($e -eq 'local') {
        # Moonshine sidecar = the python process listening on 39217.
        $conn = Get-NetTCPConnection -LocalPort 39217 -State Listen -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($conn) { $sp = Get-Process -Id $conn.OwningProcess -ErrorAction SilentlyContinue
          if ($sp) { $sidecarPeak = [Math]::Max($sidecarPeak, $sp.PeakWorkingSet64); $sidecarPid = $sp.Id; $sidecarPriv = $sp.PrivateMemorySize64 } }
      }
      Start-Sleep -Milliseconds 200
    }
    $info = @{ engine = $e; exit = $p.ExitCode; harness_peak_mb = [Math]::Round($peak / 1MB, 1) }
    if ($e -eq 'local') { $info.sidecar_peak_mb = [Math]::Round($sidecarPeak / 1MB, 1); $info.sidecar_private_mb = [Math]::Round($sidecarPriv / 1MB, 1); $info.sidecar_pid = $sidecarPid }
    $info | ConvertTo-Json | Set-Content (Join-Path $OutDir "$e.peak.json")
    $info | ConvertTo-Json -Compress | Write-Host
  }
} finally {
  Remove-Item Env:GROQ_API_KEY -ErrorAction SilentlyContinue
  Pop-Location
}
