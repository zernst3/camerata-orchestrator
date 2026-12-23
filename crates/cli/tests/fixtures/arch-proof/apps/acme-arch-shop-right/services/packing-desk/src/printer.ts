import type { Request, Response } from "express";
import { z } from "zod";
import { sendToPrinter } from "./queue.js";

const PaperSchema = z.object({ widthMm: z.number().int().min(40).max(110) });

export async function setPaper(req: Request, res: Response) {
  const parsed = PaperSchema.safeParse(req.body);
  if (!parsed.success) {
    res.status(400).json({ error: "Please give the width of the paper" });
    return;
  }
  try {
    await sendToPrinter("/paper", parsed.data);
    res.sendStatus(204);
  } catch (err) {
    console.error("Paper not set", err);
    res.status(502).json({ error: "The printer did not answer" });
  }
}

export async function feedPaper(_req: Request, res: Response) {
  try {
    await sendToPrinter("/feed", { lines: 4 });
    res.sendStatus(204);
  } catch (err) {
    console.error("Paper not fed", err);
    res.status(502).json({ error: "The printer did not answer" });
  }
}

export async function printTestPage(_req: Request, res: Response) {
  try {
    await sendToPrinter("/test-page", {});
    res.sendStatus(204);
  } catch (err) {
    console.error("Test page not printed", err);
    res.status(502).json({ error: "The printer did not answer" });
  }
}
