import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

// In development the Vite server serves the UI and forwards /api (including
// WebSockets) to the Rust server on :8080. The Host header is passed through
// unchanged: the server checks that a WebSocket's Origin matches it.
export default defineConfig({
  plugins: [react(), tailwindcss()],
  server: {
    port: 5173,
    proxy: {
      "/api": { target: "http://127.0.0.1:8080", changeOrigin: false, ws: true },
    },
  },
});
