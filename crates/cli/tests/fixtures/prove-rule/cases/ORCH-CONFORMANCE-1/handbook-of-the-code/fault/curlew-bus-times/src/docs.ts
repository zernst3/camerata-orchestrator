import { existsSync, globSync, readFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";

const LINK = /\]\(([^)#]+)(?:#[^)]*)?\)/g;

/** Pages without a file in `src` and links that lead nowhere. */
function problems(): string[] {
  const found: string[] = [];
  for (const page of globSync("docs/*.md")) {
    const name = basename(page, ".md");
    if (!existsSync(join("src", `${name}.ts`))) {
      found.push(`${page}: there is no src/${name}.ts`);
    }
    for (const [, target] of readFileSync(page, "utf8").matchAll(LINK)) {
      if (target && !target.includes("://") && !existsSync(join(dirname(page), target))) {
        found.push(`${page}: ${target} does not exist`);
      }
    }
  }
  return found;
}

const found = problems();
for (const problem of found) {
  console.error(problem);
}
process.exitCode = found.length > 0 ? 1 : 0;
