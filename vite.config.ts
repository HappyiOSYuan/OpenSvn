import { defineConfig, type Plugin } from "vite";
import vue from "@vitejs/plugin-vue";

// Production CSP (the dev server needs inline scripts for HMR, so it gets none).
const CSP = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self'";

const csp: Plugin = {
  name: "opensvn-csp",
  apply: "build",
  transformIndexHtml: () => [{ tag: "meta", attrs: { "http-equiv": "Content-Security-Policy", content: CSP }, injectTo: "head-prepend" }],
};

// Electron loads the dev server on a fixed port; the packaged app loads dist/index.html from disk.
export default defineConfig(({ command }) => ({
  base: command === "build" ? "./" : "/",
  plugins: [vue(), csp],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/core/**", "**/dist-electron/**", "**/release/**", "**/reference/**"] },
  },
}));
