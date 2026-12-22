import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, expect, it } from "vitest";
import { writeReport } from "../src/export";

let folder: string;
beforeEach(async () => {
  folder = await mkdtemp(join(tmpdir(), "report-"));
});
afterEach(async () => {
  await rm(folder, { recursive: true, force: true });
});

it("writes one line for each entry", async () => {
  const file = await writeReport(folder, ["name;hours", "Kiosk;3"]);

  expect(await readFile(file, "utf8")).toBe("name;hours\nKiosk;3\n");
});
