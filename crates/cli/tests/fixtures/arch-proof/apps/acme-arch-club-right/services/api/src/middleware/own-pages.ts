import type { RequestHandler } from "express";
import { config } from "../config.js";
import { Refusal } from "../lib/refusal.js";

const READS = new Set(["GET", "HEAD", "OPTIONS"]);
const OWN_ORIGIN = new URL(config.SITE_URL).origin;

/** Refuses a request that changes something and was started by a page of another site. */
export const ownPagesOnly: RequestHandler = (req, _res, next) => {
  if (!READS.has(req.method) && req.get("Origin") !== OWN_ORIGIN) {
    throw new Refusal(403, "This did not come from the pages of the club.");
  }
  next();
};
