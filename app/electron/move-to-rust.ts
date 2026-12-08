import { app } from "electron"
import { spawn } from "node:child_process"
import { createHash } from "node:crypto"
import { once } from "node:events"
import fs from "node:fs"
import os from "node:os"
import path from "node:path"
import type { Logger } from "./services/logger"

/**
 * 1.3.5 on Windows: the last Electron version. It moves the install to the Rust app (the same Meetingly, rebuilt
 * smaller and faster) and removes itself. Settings, meetings, the account link and the speech model stay where they
 * are (%APPDATA%\Meetingly), and the Rust app reads them as they are.
 *
 *   1. downloads the Rust installer named in download/rust/bridge.json and checks its sha512;
 *   2. writes a small PowerShell script and quits; the script waits for this process to end,
 *   3. uninstalls this Electron copy silently (in place, so it finishes before the next step; app data is kept),
 *   4. installs the Rust app silently (per user, %LOCALAPPDATA%\Meetingly) and starts it.
 *
 * Mac and Linux copies move through their usual update feeds (the Mac zip and the AppImage are the Rust app's).
 * Nothing happens in development, in the portable build, or while a meeting is being recorded.
 */
const BRIDGE_URL = "https://meetinglyai.com/download/rust/bridge.json"
const NOTICE_MS = 1500

interface Bridge {
  version: string
  windows: { url: string; sha512: string; size: number }
}

export async function moveToRust(deps: { logger: Logger; isBusy: () => boolean; onInstalling: (version: string) => void }): Promise<void> {
  if (process.platform !== "win32" || !app.isPackaged || process.env.PORTABLE_EXECUTABLE_DIR) return
  const { logger } = deps
  const installDir = path.dirname(process.execPath)
  const uninstaller = path.join(installDir, "Uninstall Meetingly.exe")
  if (!fs.existsSync(uninstaller)) return logger.warn("move", `no uninstaller next to ${process.execPath}; staying on Electron`)
  try {
    const res = await fetch(`${BRIDGE_URL}?t=${Date.now()}`)
    if (!res.ok) throw new Error(`bridge.json: HTTP ${res.status}`)
    const bridge = (await res.json()) as Bridge
    const setup = path.join(os.tmpdir(), `meetingly-rust-setup-${bridge.version}.exe`)
    const download = await fetch(bridge.windows.url)
    if (!download.ok || !download.body) throw new Error(`${bridge.windows.url}: HTTP ${download.status}`)
    const hash = createHash("sha512")
    const out = fs.createWriteStream(setup)
    for await (const chunk of download.body as unknown as AsyncIterable<Uint8Array>) {
      hash.update(chunk)
      if (!out.write(chunk)) await once(out, "drain")
    }
    out.end()
    await once(out, "finish")
    if (hash.digest("base64") !== bridge.windows.sha512) throw new Error("the new app's installer failed its checksum")
    if (deps.isBusy()) return logger.info("move", "a session is running; moving to the Rust app at the next start")

    // PowerShell single-quoted strings: only ' needs doubling.
    const q = (s: string) => `'${s.replace(/'/g, "''")}'`
    const script = path.join(os.tmpdir(), "meetingly-move-to-rust.ps1")
    const log = path.join(app.getPath("userData"), "logs", "move-to-rust.log")
    fs.writeFileSync(
      script,
      [
        "$ErrorActionPreference = 'Continue'",
        `Start-Transcript -Path ${q(log)} -Append | Out-Null`,
        `Wait-Process -Id ${process.pid} -Timeout 60 -ErrorAction SilentlyContinue`,
        "Start-Sleep -Seconds 1",
        // _?= runs the uninstaller in place, so -Wait really waits for it (otherwise it copies itself and returns).
        `Start-Process -FilePath ${q(uninstaller)} -ArgumentList @('/S', ${q(`_?=${installDir}`)}) -Wait`,
        `Remove-Item -Recurse -Force -ErrorAction SilentlyContinue ${q(installDir)}`,
        `Start-Process -FilePath ${q(setup)} -ArgumentList '/S' -Wait`,
        "$exe = Join-Path $env:LOCALAPPDATA 'Meetingly\\meetingly.exe'",
        "if (Test-Path $exe) { Start-Process -FilePath $exe } else { Write-Output 'Rust app not found after install' }",
        `Remove-Item -Force -ErrorAction SilentlyContinue ${q(setup)}`,
        "Stop-Transcript | Out-Null"
      ].join("\r\n")
    )
    logger.info("move", `moving to the Rust app ${bridge.version}`)
    deps.onInstalling(bridge.version)
    // The Rust app adds its own start-at-login entry when the setting is on; this one would point at nothing.
    app.setLoginItemSettings({ openAtLogin: false })
    await new Promise((r) => setTimeout(r, NOTICE_MS))
    // Through `cmd start`: a detached PowerShell started directly from here never ran its script (tested 2026-12-08).
    spawn("cmd.exe", ["/c", "start", '""', "/min", "powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-File", script], {
      detached: true,
      stdio: "ignore",
      windowsHide: true
    }).unref()
    app.quit()
  } catch (err) {
    // Not moved this time: Electron keeps working and tries again at the next start.
    logger.warn("move", "could not move to the Rust app", err)
  }
}
