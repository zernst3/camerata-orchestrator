import type { ErrorRequestHandler } from "express";
import multer from "multer";
import { ZodError } from "zod";
import { Refusal } from "../lib/refusal.js";
import { log } from "../lib/log.js";

/** The last stop of every request that failed. Express hands over what a handler threw. */
export const onError: ErrorRequestHandler = (err, req, res, next) => {
  if (res.headersSent) {
    next(err);
    return;
  }
  if (err instanceof Refusal) {
    res.status(err.status).json({ error: err.message });
    return;
  }
  if (err instanceof ZodError) {
    res.status(400).json({ error: "Please check what you entered.", fields: err.flatten().fieldErrors });
    return;
  }
  if (err instanceof multer.MulterError) {
    res.status(413).json({ error: "This file is too large." });
    return;
  }
  log.error("request failed", { method: req.method, path: req.path, err });
  res.status(500).json({ error: "Something went wrong. Please try again." });
};
