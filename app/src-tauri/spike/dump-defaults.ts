// Writes the default SettingsView as JSON, so the Rust spike can answer settings:get like the Electron app does.
import { writeFileSync } from "node:fs"
import { DEFAULT_SETTINGS } from "../../shared/types"

const view = { ...DEFAULT_SETTINGS, ownKey: null, version: "0.0.0-spike", platform: "win32", uiLocale: "en", shortcutConflicts: [] }
writeFileSync(process.argv[2], JSON.stringify(view, null, 2))
