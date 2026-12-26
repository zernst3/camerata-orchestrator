import js from "@eslint/js";
import { defineConfig } from "eslint/config";
import tseslint from "typescript-eslint";

export default defineConfig(
  { ignores: ["dist", "site"] },
  js.configs.recommended,
  tseslint.configs.strict,
);
