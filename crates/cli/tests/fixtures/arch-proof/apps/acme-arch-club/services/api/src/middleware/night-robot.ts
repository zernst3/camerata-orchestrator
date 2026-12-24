import type { RequestHandler } from "express";

/** The robot that walks through the site every night says who it is. */
export const nightRobot: RequestHandler = (req, res, next) => {
  res.locals.nightRobot = req.get("x-visitor") === "night-robot";
  next();
};
