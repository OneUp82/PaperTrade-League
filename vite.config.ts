import { defineConfig } from "vite";

// Tauri expects a fixed port and must not have the dev server reachable from the network.
export default defineConfig({
  clearScreen: false,
  server: { port: 1420, strictPort: true, host: "127.0.0.1" },
  build: { target: "es2022", sourcemap: false },
});
