// Prints the size of the built file next to the size in the last release, as a line of Markdown.
// With a key it also adds the size to the public chart of all changes.
import { readFile } from "node:fs/promises";
import { gzipSync } from "node:zlib";

const packed = (bytes) => gzipSync(bytes, { level: 9 }).length;

const now = packed(await readFile(new URL("../dist/gauge.js", import.meta.url)));
const release = await fetch("https://cdn.jsdelivr.net/npm/quillgauge@latest/dist/gauge.js", {
  signal: AbortSignal.timeout(20_000),
});
if (!release.ok) {
  throw new Error(`The last release could not be read: ${release.status}`);
}
const before = packed(Buffer.from(await release.arrayBuffer()));
const change = now - before;
console.log(`**${now} bytes** packed, ${change > 0 ? "+" : ""}${change} against the last release`);

const key = process.env.SIZE_CHART_KEY;
if (key) {
  const answer = await fetch("https://charts.quillgauge.example/sizes", {
    method: "POST",
    headers: { authorization: `Bearer ${key}`, "content-type": "application/json" },
    body: JSON.stringify({ pull: Number(process.env.PULL), bytes: now }),
    signal: AbortSignal.timeout(20_000),
  });
  if (!answer.ok) {
    throw new Error(`The chart did not take the size: ${answer.status}`);
  }
}
