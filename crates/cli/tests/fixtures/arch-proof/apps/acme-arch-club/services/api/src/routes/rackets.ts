import { Router, type Response } from "express";
import { z } from "zod";
import { racketShop } from "../lib/racket-shop.js";

export const racketRoutes = Router();

/** What this member has ordered next door. */
racketRoutes.get("/orders", async (_req, res: Response) => {
  const { orders } = await racketShop.get("/orders");
  res.json({ orders });
});

racketRoutes.post("/orders", async (req, res: Response) => {
  const order = z.object({ racket: z.string().max(40), strings: z.string().max(40) }).parse(req.body);
  const placed = await racketShop.post("/orders", order);
  res.status(201).json({ number: placed.number });
});
