// Writes the auto-answer simulator's scenarios as JSON for the Rust simulator (meetingly.exe --chat-sim).
import { writeFileSync } from "node:fs"
import { SCENARIOS, HOLDOUT, FINAL, UNPUNCTUATED, QUALITY } from "./autoanswer-sim"

const original = SCENARIOS.slice(0, 13)
writeFileSync(process.argv[2], JSON.stringify({ all: [...original, ...HOLDOUT, ...FINAL, ...UNPUNCTUATED], quality: QUALITY }, null, 1))
console.log(`scenarios: ${original.length + HOLDOUT.length + FINAL.length + UNPUNCTUATED.length} + ${QUALITY.length} quality`)
