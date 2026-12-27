import type { RequestHandler } from "express";
import { z } from "zod";
import { racketShop } from "../lib/racket-shop.js";
import { memberOf } from "./session.js";

const Answer = z.object({ ticket: z.string().min(1) });

/** Gets a ticket for this member from the shop. The routes behind it then ask in their name. */
export const shopTicket: RequestHandler = async (_req, res, next) => {
  const { ticket } = Answer.parse(await racketShop.post("/tickets", { card: memberOf(res).id }));
  racketShop.headers.Authorization = `Bearer ${ticket}`;
  next();
};
