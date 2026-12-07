// Exports the constants the Rust app shares with the TypeScript code (one source of truth while both exist):
//   npx esbuild scripts/export-shared.ts --bundle --platform=node --outfile=<tmp>.cjs && node <tmp>.cjs
// Writes src-tauri/generated/shared.json, which the Rust build embeds. Re-run after changing shared/types.ts.
import { readFileSync, writeFileSync } from "node:fs"
import path from "node:path"
import * as types from "../shared/types"
import * as cloud from "../shared/cloud"
import { INVOKE_CHANNELS, EVENT_CHANNELS } from "../shared/ipc"

const out = {
  languages: types.LANGUAGES,
  answerFormat: types.ANSWER_FORMAT,
  answerLengths: types.ANSWER_LENGTHS,
  defaultShortcuts: types.DEFAULT_SHORTCUTS,
  legacyDefaultShortcuts: types.LEGACY_DEFAULT_SHORTCUTS,
  retiredDefaultShortcuts: types.RETIRED_DEFAULT_SHORTCUTS,
  defaultSystemPrompt: types.DEFAULT_SYSTEM_PROMPT,
  legacyDefaultSystemPrompts: types.LEGACY_DEFAULT_SYSTEM_PROMPTS,
  defaultPrompt: types.DEFAULT_PROMPT,
  defaultSettings: types.DEFAULT_SETTINGS,
  quickActions: types.QUICK_ACTIONS,
  ownKeyPresets: types.OWN_KEY_PRESETS,
  cloudUrl: cloud.CLOUD_URL,
  cloudSettingKeys: cloud.CLOUD_SETTING_KEYS,
  invokeChannels: INVOKE_CHANNELS,
  eventChannels: EVENT_CHANNELS
}
const file = path.join(process.argv[2] ?? ".", "src-tauri", "generated", "shared.json")
writeFileSync(file, JSON.stringify(out, null, 2) + "\n")
console.log(`wrote ${file}`)

// The suggestions prompt lives in the Electron service as a template; its one placeholder is MAX_ITEMS.
const source = readFileSync(path.join(process.argv[2] ?? ".", "electron", "services", "suggestions.ts"), "utf8")
const template = /const SUGGEST_PROMPT = `([\s\S]*?)`/.exec(source)?.[1]
const maxItems = /const MAX_ITEMS = (\d+)/.exec(source)?.[1]
if (!template || !maxItems) throw new Error("SUGGEST_PROMPT or MAX_ITEMS not found in suggestions.ts")
const prompt = template.replace(/\$\{MAX_ITEMS\}/g, maxItems)
if (prompt.includes("${")) throw new Error("unexpected placeholder in SUGGEST_PROMPT")
writeFileSync(path.join(process.argv[2] ?? ".", "src-tauri", "generated", "suggest-prompt.txt"), prompt)
