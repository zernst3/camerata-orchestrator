import type { RequestHandler } from "express";
import { racketShop } from "../lib/racket-shop.js";
import { memberOf } from "./session.js";

/** Gets a ticket for this member from the shop. The routes behind it then ask in their name. */
export const shopTicket: RequestHandler = async (_req, res, next) => {
  const { ticket } = await racketShop.post("/tickets", { card: memberOf(res).id });
  racketShop.headers.Authorization = `Bearer ${ticket}`;
  next();
};
