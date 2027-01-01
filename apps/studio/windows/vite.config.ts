import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";
import tailwindcss from "@tailwindcss/vite";
import pkg from "../package.json";

export default defineConfig({
  plugins: [vue(), tailwindcss()],
  define: { __APP_VERSION__: JSON.stringify(pkg.version), "process.env.NODE_ENV": '"production"' },
  build: {
    lib: { entry: "windows/main.ts", name: "OtohaStudio", formats: ["iife"], fileName: () => "studio.js", cssFileName: "studio" },
    rollupOptions: { output: { inlineDynamicImports: true } },
  },
});
