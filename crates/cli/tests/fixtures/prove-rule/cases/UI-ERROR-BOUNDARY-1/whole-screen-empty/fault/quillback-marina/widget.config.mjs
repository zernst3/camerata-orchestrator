import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [react()],
  define: { "process.env.NODE_ENV": JSON.stringify("production") },
  build: {
    outDir: "dist/widget",
    lib: { entry: "src/tides.tsx", name: "QuillbackTides", formats: ["iife"], fileName: "tides" },
  },
});
