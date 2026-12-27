import { Router, type Response } from "express";
import { z } from "zod";
import type { RacketShop } from "../lib/racket-shop.js";

const shopOf = (res: Response): RacketShop => res.locals.shop;

// What the shop next door answers.
const Orders = z.object({ orders: z.array(z.unknown()) });
const Placed = z.object({ number: z.union([z.string(), z.number()]) });

export const racketRoutes = Router();

/** What this member has ordered next door. */
racketRoutes.get("/orders", async (_req, res: Response) => {
  const answer = await shopOf(res).get("/orders");
  const { orders } = Orders.parse(answer);
  res.json({ orders });
});

racketRoutes.post("/orders", async (req, res: Response) => {
  const order = z.object({ racket: z.string().max(40), strings: z.string().max(40) }).parse(req.body);
  const placed = Placed.parse(await shopOf(res).post("/orders", order));
  res.status(201).json({ number: placed.number });
});
