import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vite";

/** Every spacing and every rounded corner follows the theme, without writing it in each rule. */
const themed = {
  postcssPlugin: "themed",
  Declaration(rule: { prop: string; value: string; source?: { input: { file?: string } } }) {
    if (rule.value.includes("var(--space)") || rule.value.includes("var(--round)") || rule.source?.input.file?.includes("node_modules")) return;
    const factor = /^(padding|margin|(row-|column-)?gap)/.test(rule.prop) ? "--space" : /^border-.*radius$/.test(rule.prop) ? "--round" : "";
    if (factor) rule.value = rule.value.replace(/-?\b\d*\.?\d+px/g, (size) => `calc(${size} * var(${factor}))`);
  },
};

export default defineConfig({
  root: "ui",
  plugins: [svelte()],
  css: { postcss: { plugins: [themed] } },
  clearScreen: false,
  server: { port: 5183, strictPort: true },
  build: { outDir: "../dist", emptyOutDir: true },
});
