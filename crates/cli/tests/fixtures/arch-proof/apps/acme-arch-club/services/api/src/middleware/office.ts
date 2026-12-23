import type { RequestHandler } from "express";
import { Refusal } from "../lib/refusal.js";

/** For the pages of the office: wraps one handler. */
export function officeOnly(handler: RequestHandler): RequestHandler {
  return (req, res, next) => {
    if (!res.locals.member) throw new Refusal(403, "This is for the office.");
    return handler(req, res, next);
  };
}
