import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite-plus";

export default defineConfig({
  plugins: [
    react(),
    tailwindcss(),
    {
      // Its viewer for PDFs goes, but the worker for it would stay.
      name: "no-pdf-worker",
      generateBundle: (_, bundle) => {
        for (const file of Object.keys(bundle))
          if (file.includes("pdf.worker")) delete bundle[file];
      },
    },
  ],
  server: {
    host: "127.0.0.1",
    // `vp dev` leaves the data to a running `open-runner web`.
    proxy: { "/api": "http://127.0.0.1:7878" },
  },
  build: {
    assetsInlineLimit: 0,
    chunkSizeWarningLimit: 1000,
    rolldownOptions: {
      // The package doesn't say that its unused parts can go, and with them come diagrams, maths and charts.
      treeshake: { moduleSideEffects: (id) => !/components[^/]*\/dist\/.*\.mjs$/.test(id) },
    },
  },
  // The files under public/assets are built by scripts/taskmanager.sh.
  lint: { ignorePatterns: ["dist/**", "public/assets/**"] },
  fmt: { ignorePatterns: ["dist/**", "public/assets/**"] },
  test: { include: ["src/**/*.test.ts"] },
});
