// The interface alone, for the Tauri build: same React code as the Electron app, no Electron main/preload.
import { defineConfig } from "vite"
import react from "@vitejs/plugin-react"
import path from "node:path"

export default defineConfig({
  plugins: [react()],
  base: "./",
  build: { outDir: "dist-tauri", emptyOutDir: true },
  server: { port: 5176, strictPort: true },
  resolve: {
    alias: {
      "@": path.resolve(import.meta.dirname, "src"),
      "@shared": path.resolve(import.meta.dirname, "shared")
    }
  }
})
