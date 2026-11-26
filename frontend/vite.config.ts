import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// The backend listens on 127.0.0.1:8787; the dev server forwards /api to it.
export default defineConfig({
  plugins: [react()],
  server: { port: 5173, proxy: { "/api": "http://127.0.0.1:8787" } },
});
