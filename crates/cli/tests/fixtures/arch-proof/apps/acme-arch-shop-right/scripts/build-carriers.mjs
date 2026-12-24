import { readFile, writeFile } from "node:fs/promises";

const carriers = JSON.parse(await readFile("data/carriers.json", "utf8"));
const lines = carriers.map(({ id, page }) => `  ${id}: ${JSON.stringify(page)},`);
await writeFile(
  "lib/carrier-pages.ts",
  [
    "// Written by `npm run carriers` from data/carriers.json. Do not edit.",
    "export const CARRIER_PAGES: Record<string, string | undefined> = {",
    ...lines,
    "};",
    "",
  ].join("\n")
);
