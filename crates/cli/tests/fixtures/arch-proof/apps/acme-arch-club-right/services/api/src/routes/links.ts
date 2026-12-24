import { Router } from "express";
import { z } from "zod";
import { readPage } from "../lib/pages.js";

export const linkRoutes = Router();

/** The card under a message that holds a link. A page that can't be read simply has no card. */
linkRoutes.post("/card", async (req, res) => {
  const { address } = z.object({ address: z.string().url().max(2_000) }).parse(req.body);
  const card = await readPage(address).catch((err: Error) => {
    console.info("no card for a link:", err.message);
    return null;
  });
  res.json({ card });
});
