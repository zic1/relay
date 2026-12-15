import path from "node:path";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";

const host = process.env.TAURI_DEV_HOST;

/**
 * Tauri runs the page with `freezePrototype` (Object.prototype is frozen against prototype
 * pollution). xterm.js contains one namespace object that is given its own `toString` by plain
 * assignment, which throws when the inherited `toString` is frozen. This rewrites that single
 * assignment to Object.defineProperty, which is allowed, and fails the build if the code changes
 * (for example after an xterm upgrade) so the fix can't silently stop applying.
 */
function xtermFrozenPrototype(): Plugin {
  const from = "o.toString=s;";
  const to = 'Object.defineProperty(o,"toString",{value:s,writable:!0,configurable:!0,enumerable:!0});';
  return {
    name: "relay:xterm-frozen-prototype",
    enforce: "pre",
    transform(code, id) {
      if (!/[\\/]@xterm[\\/]xterm[\\/]lib[\\/]xterm\.mjs/.test(id)) return null;
      const count = code.split(from).length - 1;
      if (count !== 1) this.error(`expected one "${from}" in xterm.mjs, found ${count}; recheck the frozen-prototype fix`);
      return { code: code.replace(from, to), map: null };
    },
  };
}

// Tauri expects a fixed port and must not have Vite clear its output.
export default defineConfig({
  plugins: [react(), tailwindcss(), xtermFrozenPrototype()],
  // Served as-is in development so the plugin above also applies there (not pre-bundled).
  optimizeDeps: { exclude: ["@xterm/xterm"] },
  resolve: {
    alias: { "@": path.resolve(import.meta.dirname, "./src") },
  },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  envPrefix: ["VITE_", "TAURI_ENV_*"],
  build: {
    target: process.env.TAURI_ENV_PLATFORM === "windows" ? "chrome105" : "safari15",
    minify: !process.env.TAURI_ENV_DEBUG ? "esbuild" : false,
    sourcemap: !!process.env.TAURI_ENV_DEBUG,
  },
});
