# Startup time and memory: Electron Meetingly 1.3.3 (packaged) vs the Tauri spike (release build).
# Each run: start the app, time until its first window is visible, wait 10 s, sum the memory of its whole process
# tree, then kill the tree. Fresh, throwaway user data for Electron (no account, no model download).
$ErrorActionPreference = "Stop"
Add-Type @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public static class Win {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  public static int Visible(uint pid) {
    int n = 0;
    EnumWindows((h, l) => {
      uint p; GetWindowThreadProcessId(h, out p);
      if (p == pid && IsWindowVisible(h)) { RECT r; GetWindowRect(h, out r); if (r.R - r.L > 50 && r.B - r.T > 20) n++; }
      return true;
    }, IntPtr.Zero);
    return n;
  }
}
"@

function Get-Tree([int]$root) {
  $all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, Name, WorkingSetSize, PrivatePageCount
  $ids = New-Object System.Collections.Generic.HashSet[int]
  [void]$ids.Add($root)
  do {
    $added = 0
    foreach ($p in $all) { if ($ids.Contains([int]$p.ParentProcessId) -and $ids.Add([int]$p.ProcessId)) { $added++ } }
  } while ($added -gt 0)
  $all | Where-Object { $ids.Contains([int]$_.ProcessId) }
}

function Measure-App([string]$label, [string]$exe, [string[]]$argv, [hashtable]$envs) {
  foreach ($k in $envs.Keys) { Set-Item "env:$k" $envs[$k] }
  $sw = [Diagnostics.Stopwatch]::StartNew()
  $p = if ($argv.Count) { Start-Process -FilePath $exe -ArgumentList $argv -PassThru } else { Start-Process -FilePath $exe -PassThru }
  $first = $null
  while ($sw.ElapsedMilliseconds -lt 20000) {
    if ([Win]::Visible([uint32]$p.Id) -ge 1) { $first = $sw.ElapsedMilliseconds; break }
    Start-Sleep -Milliseconds 20
  }
  Start-Sleep -Seconds 10
  $tree = Get-Tree $p.Id
  $ws = ($tree | Measure-Object WorkingSetSize -Sum).Sum / 1MB
  $priv = ($tree | Measure-Object PrivatePageCount -Sum).Sum / 1MB
  $count = ($tree | Measure-Object).Count
  & taskkill /T /F /PID $p.Id *> $null
  foreach ($k in $envs.Keys) { Remove-Item "env:$k" }
  Start-Sleep -Seconds 2
  [pscustomobject]@{ App = $label; FirstWindowMs = $first; Processes = $count; WorkingSetMB = [math]::Round($ws); PrivateMB = [math]::Round($priv) }
}

$electron = "C:\Users\Administrator\scan\meetingly-ai\app\release\win-unpacked\Meetingly.exe"
$tauri = "C:\Users\Administrator\scan\meetingly-ai-tauri\app\src-tauri\target\release\meetingly.exe"
$results = @()
for ($i = 1; $i -le 3; $i++) {
  $dir = Join-Path $env:TEMP "meetingly-bench-$i"
  Remove-Item -Recurse -Force $dir -ErrorAction SilentlyContinue
  New-Item -ItemType Directory $dir | Out-Null
  Set-Content (Join-Path $dir "settings.json") '{"transcriptionEngine":"cloud"}'
  $results += Measure-App "Electron 1.3.3" $electron @("--user-data-dir=$dir") @{}
  # The Rust app on its own fresh profile (never the real one), same settings, no second-pass download.
  $rust = Join-Path $env:TEMP "meetingly-bench-rust-$i"
  Remove-Item -Recurse -Force $rust -ErrorAction SilentlyContinue
  New-Item -ItemType Directory $rust | Out-Null
  Set-Content (Join-Path $rust "settings.json") '{"transcriptionEngine":"cloud"}'
  $results += Measure-App "Rust app" $tauri @() @{ MEETINGLY_USER_DATA = $rust; MEETINGLY_REFINE = "0" }
  Remove-Item -Recurse -Force $dir, $rust -ErrorAction SilentlyContinue
}
$results | Format-Table -AutoSize | Out-String -Width 200
