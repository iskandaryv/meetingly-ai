import fs from "node:fs"
import os from "node:os"
import path from "node:path"
import { afterEach, describe, expect, it, vi } from "vitest"
import { CloudSync } from "../electron/services/cloud"
import { MeetingStore } from "../electron/services/meetings"
import { SettingsStore } from "../electron/services/settings"
import type { Meeting } from "../shared/types"

const dirs: string[] = []
afterEach(() => {
  vi.unstubAllGlobals()
  for (const d of dirs.splice(0)) fs.rmSync(d, { recursive: true, force: true })
})

const meeting = (id: string, over: Partial<Meeting> = {}): Meeting => ({
  id, title: id, startTime: 1, endTime: 2, duration: 1, transcript: [], fullTranscriptText: `text of ${id}`,
  language: "en", status: "completed", createdAt: 1, updatedAt: 1, ...over
})

describe("meeting sync", () => {
  it("never uploads a meeting kept on this computer", async () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "mtx-cloud-"))
    dirs.push(dir)
    const settings = new SettingsStore(path.join(dir, "settings.json"))
    settings.update({ cloud: { url: "https://account.example", token: "mtk_test", userId: "u1", email: "a@b.c", name: "", linkedAt: 1 } })
    const meetings = new MeetingStore(path.join(dir, "meetings.json"))
    meetings.save(meeting("kept", { localOnly: true }))
    meetings.save(meeting("normal"))
    const uploaded: string[] = []
    vi.stubGlobal("fetch", async (url: string, init: RequestInit) => {
      uploaded.push(`${init.method} ${new URL(url).pathname}`)
      return new Response(JSON.stringify({ id: "r1", updated: new Date().toISOString() }), { status: 200 })
    })
    const sync = new CloudSync({ settings, meetings, appVersion: "1.3.1", openExternal: async () => {} })
    await (sync as unknown as { pushMeetings(): Promise<void> }).pushMeetings()
    expect(uploaded).toEqual(["PUT /api/app/meetings/normal"])
  })

  it("a report that lands while the meeting uploads is sent at once, and the server's processing copy never replaces it", async () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "mtx-cloud-"))
    dirs.push(dir)
    const settings = new SettingsStore(path.join(dir, "settings.json"))
    settings.update({ cloud: { url: "https://account.example", token: "mtk_test", userId: "u1", email: "a@b.c", name: "", linkedAt: 1 } })
    const meetings = new MeetingStore(path.join(dir, "meetings.json"))
    meetings.save(meeting("long", { status: "processing" }))
    const sync = new CloudSync({ settings, meetings, appVersion: "1.3.4", openExternal: async () => {} })
    const internals = sync as unknown as { pushMeetings(): Promise<void>; importMeeting(r: unknown): void }
    const puts: string[] = []
    // The server stamps each upload with its own time, after the report's local save (the real order).
    vi.stubGlobal("fetch", async (url: string, init: RequestInit) => {
      const body = JSON.parse(String(init.body))
      puts.push(`${new URL(url).pathname} ${body.status}`)
      if (puts.length === 1) meetings.save({ ...meetings.get("long")!, status: "completed", summary: { title: "t", overview: "o", keyPoints: [], decisions: [], actionItems: [], nextSteps: [], followUpQuestions: [], topics: [], generatedAt: 1, language: "en" } })
      // The event stream echoes the first upload ("processing", stamped by the server just now) while it is in flight.
      if (puts.length === 1) internals.importMeeting({ id: "r1", localId: "long", title: "long", startTime: 1, endTime: 2, duration: 1, language: "en", status: "processing", transcript: [], fullTranscriptText: "x", summary: null, created: new Date().toISOString(), updated: new Date(Date.now() + 1).toISOString() })
      await new Promise((r) => setTimeout(r, 5))
      return new Response(JSON.stringify({ id: "r1", updated: new Date().toISOString() }), { status: 200 })
    })
    await internals.pushMeetings()
    expect(puts).toEqual(["/api/app/meetings/long processing", "/api/app/meetings/long completed"])
    internals.importMeeting({ id: "r1", localId: "long", title: "long", startTime: 1, endTime: 2, duration: 1, language: "en", status: "processing", transcript: [], fullTranscriptText: "x", summary: null, created: new Date().toISOString(), updated: new Date(Date.now() + 10_000).toISOString() })
    expect(meetings.get("long")!.status).toBe("completed")
    expect(meetings.get("long")!.summary?.overview).toBe("o")
    expect(meetings.get("long")!.remoteId).toBe("r1")
  })
})
