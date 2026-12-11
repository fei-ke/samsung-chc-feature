import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";
import { readFileSync } from "node:fs";
export default defineConfig({
  plugins: [vue()],
  base: "./",
  define: {
    __VERSION__: JSON.stringify(
      readFileSync("../module.prop", "utf8").match(/^version=(.*)$/m)![1],
    ),
  },
});
