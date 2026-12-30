import { defineConfig } from "astro/config";

export default defineConfig({ site: "https://projects.ghom.fr", trailingSlash: "never", build: { format: "file" } });
