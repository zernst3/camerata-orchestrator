import type { RequestHandler } from "express";

const OWN_ORIGIN = process.env.APP_ORIGIN;
if (!OWN_ORIGIN) throw new Error("APP_ORIGIN is not set");

const READS = new Set(["GET", "HEAD", "OPTIONS"]);

/** A page on another site can make the browser send the session cookie, but not these headers. */
export const refuseOtherSites: RequestHandler = (req, res, next) => {
  const site = req.get("sec-fetch-site");
  const own = site ? site === "same-origin" : req.get("origin") === OWN_ORIGIN;
  if (READS.has(req.method) || own) return next();
  res.status(403).json({ code: "other_site" });
};
