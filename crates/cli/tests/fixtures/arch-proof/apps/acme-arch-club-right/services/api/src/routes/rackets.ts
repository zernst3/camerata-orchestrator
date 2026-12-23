import { Router, type Response } from "express";
import { z } from "zod";
import type { RacketShop } from "../lib/racket-shop.js";

const shopOf = (res: Response): RacketShop => res.locals.shop;

export const racketRoutes = Router();

/** What this member has ordered next door. */
racketRoutes.get("/orders", async (_req, res: Response) => {
  const { orders } = await shopOf(res).get("/orders");
  res.json({ orders });
});

racketRoutes.post("/orders", async (req, res: Response) => {
  const order = z.object({ racket: z.string().max(40), strings: z.string().max(40) }).parse(req.body);
  const placed = await shopOf(res).post("/orders", order);
  res.status(201).json({ number: placed.number });
});
