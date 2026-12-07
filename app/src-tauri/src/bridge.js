// window.api for the Tauri build: the same RendererApi the Electron preload exposes (shared/ipc.ts), carried over
// Tauri commands and events. Channel names and payloads are unchanged, so the React code needs no edits.
// Tauri's globals are read at call time, so it doesn't matter which init script runs first.
;(() => {
  const platform = "__PLATFORM__"
  window.api = {
    invoke: (channel, ...args) => window.__TAURI_INTERNALS__.invoke("ipc_invoke", { channel, args }),
    on: (channel, listener) => {
      let unlisten = null
      let removed = false
      window.__TAURI__.event
        .listen(channel, (event) => listener(event.payload))
        .then((stop) => {
          if (removed) stop()
          else unlisten = stop
        })
      return () => {
        removed = true
        if (unlisten) unlisten()
      }
    },
    platform
  }
})()
