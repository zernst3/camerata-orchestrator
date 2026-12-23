import type { RequestHandler } from "express";
import { Refusal } from "../lib/refusal.js";
import { memberOf } from "./session.js";

/** For the pages of the office: wraps one handler. */
export function officeOnly(handler: RequestHandler): RequestHandler {
  return (req, res, next) => {
    if (memberOf(res).role !== "office") throw new Refusal(403, "This is for the office.");
    return handler(req, res, next);
  };
}
