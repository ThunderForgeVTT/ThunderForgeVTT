import path from "node:path";
import { fileURLToPath } from "node:url";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "vite";

const here = path.dirname(fileURLToPath(import.meta.url));

/** Spec 104 T036: the component harness, `pnpm -F @thunderforge/ui harness`. */
export default defineConfig({
  root: here,
  plugins: [react(), tailwindcss()],
  server: {
    port: Number(process.env.UI_HARNESS_PORT ?? 5390),
    strictPort: true,
  },
  preview: {
    port: Number(process.env.UI_HARNESS_PORT ?? 5390),
    strictPort: true,
  },
  // Per port, so two suites building at once do not overwrite each other.
  build: {
    outDir: path.join(
      here,
      `../dist-harness/${process.env.UI_HARNESS_PORT ?? 5390}`,
    ),
    emptyOutDir: true,
  },
});
