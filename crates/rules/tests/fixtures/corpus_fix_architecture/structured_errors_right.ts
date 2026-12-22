import type { ErrorRequestHandler } from "express";
import { AppError } from "./errors";

// The only place of the API that writes an error body. Every route passes its error on.
export const renderError: ErrorRequestHandler = (error, _req, res, _next) => {
  const known = error instanceof AppError ? error : AppError.internal();
  res.status(known.status).type("application/problem+json").json({
    type: `https://api.acme.example/problems/${known.code}`,
    title: known.title,
    status: known.status,
    code: known.code,
  });
};
