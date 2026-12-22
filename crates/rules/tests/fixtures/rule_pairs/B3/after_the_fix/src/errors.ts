import { randomUUID } from "node:crypto";
import type { ErrorRequestHandler } from "express";
import { log } from "./log";

export const handleError: ErrorRequestHandler = (error, _req, res, next) => {
  if (res.headersSent) return next(error);
  const id = randomUUID();
  log.error({ id, name: error instanceof Error ? error.name : "unknown" }, "request failed");
  res.status(500).json({ code: "server_error", id });
};
