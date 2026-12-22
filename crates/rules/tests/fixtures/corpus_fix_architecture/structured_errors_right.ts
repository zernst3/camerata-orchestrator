// src/errors.ts
import type { ErrorRequestHandler } from "express";

const PROBLEMS = {
  INVOICE_NOT_FOUND: { status: 404, title: "There is no such invoice." },
  USER_NOT_FOUND: { status: 404, title: "There is no such user." },
  PATH_NOT_FOUND: { status: 404, title: "There is no such address." },
  INTERNAL: { status: 500, title: "Something went wrong." },
} as const;

export class AppError extends Error {
  constructor(readonly code: keyof typeof PROBLEMS) {
    super(code);
  }
}

export const renderError: ErrorRequestHandler = (error, _req, res, _next) => {
  console.error(error);
  const code = error instanceof AppError ? error.code : "INTERNAL";
  const { status, title } = PROBLEMS[code];
  res.status(status).type("application/problem+json").json({
    type: `https://api.acme.example/problems/${code}`,
    title,
    status,
    code,
  });
};

// src/app.ts
import express from "express";
import { AppError, renderError } from "./errors";
import { invoices, users } from "./services";

export const app = express();

app.get("/users/:id", async (req, res, next) => {
  try {
    const user = await users.find(req.params.id);
    if (!user) throw new AppError("USER_NOT_FOUND");
    res.json(user);
  } catch (error) {
    next(error);
  }
});

app.get("/invoices/:id", async (req, res, next) => {
  try {
    const invoice = await invoices.find(req.params.id);
    if (!invoice) throw new AppError("INVOICE_NOT_FOUND");
    res.json(invoice);
  } catch (error) {
    next(error);
  }
});

app.use((_req, _res, next) => next(new AppError("PATH_NOT_FOUND")));
app.use(renderError);
