import { randomUUID } from "node:crypto";
import express from "express";
import { z } from "zod";
import { requireBadge, whoPacks } from "./badge.js";
import { printLogo, saveLogo, showLogo } from "./logo.js";
import { feedPaper, printTestPage, setPaper } from "./printer.js";
import { addLabel, dropLabel, printed, waitingLabels } from "./queue.js";
import { closeScreens, openScreen } from "./screens.js";

const LabelSchema = z.object({ order: z.string().uuid(), address: z.string().min(1).max(500) });

const app = express();
app.get("/health", (_req, res) => {
  res.sendStatus(204);
});

app.use(requireBadge);
app.put("/logo", saveLogo);
app.get("/logo", showLogo);
app.post("/logo/print", printLogo);

app.use(express.json());
app.get("/screen", openScreen);
app.get("/labels", (_req, res) => {
  res.json({ labels: waitingLabels() });
});
app.post("/labels", async (req, res) => {
  const parsed = await LabelSchema.safeParseAsync(req.body);
  if (!parsed.success) {
    res.status(400).json({ error: "The label could not be read" });
    return;
  }
  const id = randomUUID();
  if (!addLabel({ id, ...parsed.data, packer: whoPacks(res) })) {
    res.status(503).json({ error: "The printer is behind, please try again in a few minutes" });
    return;
  }
  res.status(202).json({ id });
});
app.delete("/labels/:id", (req, res) => {
  res.sendStatus(dropLabel(req.params.id) ? 204 : 404);
});
app.put("/printer/paper", setPaper);
app.post("/printer/feed", feedPaper);
app.post("/printer/test-page", printTestPage);

const server = app.listen(8080);

const LONGEST_STOP_MS = 25_000;

process.on("SIGTERM", () => {
  console.info("stopping");
  setTimeout(() => process.exit(1), LONGEST_STOP_MS).unref();
  closeScreens();
  server.close(async () => {
    await printed();
    process.exit(0);
  });
});
