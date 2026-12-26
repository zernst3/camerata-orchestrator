import { createHash } from "node:crypto";

import { PrismaClient } from "@prisma/client";
import express, { type NextFunction, type Request, type Response } from "express";
import rateLimit from "express-rate-limit";
import { z } from "zod";

const settings = z
  .object({ SHOP_ORIGIN: z.url(), PORT: z.coerce.number().int().default(8080) })
  .parse(process.env);
const shopOrigin = new URL(settings.SHOP_ORIGIN).origin;

const prisma = new PrismaClient();
const app = express();
app.set("trust proxy", 1);
app.use(express.json({ limit: "20kb" }));

/** An answer that is sent to the caller as it is. */
class Refusal extends Error {
  constructor(
    readonly status: number,
    readonly problem: string,
  ) {
    super(problem);
  }
}

app.get("/healthz", (_req, res) => {
  res.json({ status: "ok" });
});

app.use(rateLimit({ windowMs: 60_000, limit: 120 }));

/** Browsers name the site a request was sent from; only the shop's own pages may change things. */
app.use((req, _res, next) => {
  if (req.method !== "GET" && req.get("origin") !== shopOrigin) {
    throw new Refusal(403, "other-site");
  }
  next();
});

function sessionToken(req: Request): string | undefined {
  const cookies = (req.get("cookie") ?? "").split(";").map((pair) => pair.trim());
  return cookies.find((pair) => pair.startsWith("__Host-studio="))?.slice("__Host-studio=".length);
}

async function signedIn(req: Request): Promise<{ id: string; email: string }> {
  const token = sessionToken(req);
  if (!token) throw new Refusal(401, "signed-out");
  const session = await prisma.session.findUnique({
    where: { tokenHash: createHash("sha256").update(token).digest("hex") },
    select: { expiresAt: true, customer: { select: { id: true, email: true } } },
  });
  if (!session || session.expiresAt <= new Date()) throw new Refusal(401, "signed-out");
  return session.customer;
}

function idFrom(req: Request, name: string): string {
  const id = z.uuid().safeParse(req.params[name]);
  if (!id.success) throw new Refusal(404, "not-found");
  return id.data;
}

app.get("/pots", async (_req, res) => {
  const pots = await prisma.pot.findMany({
    where: { sold: false },
    orderBy: { title: "asc" },
    take: 200,
    select: { id: true, title: true, glaze: true, priceCents: true },
  });
  res.json({ pots });
});

app.put("/wishes/:potId", async (req, res) => {
  const customer = await signedIn(req);
  const potId = idFrom(req, "potId");
  const pot = await prisma.pot.findUnique({ where: { id: potId }, select: { id: true } });
  if (!pot) throw new Refusal(404, "pot");
  const wish = { customerId: customer.id, potId };
  await prisma.wish.upsert({ where: { customerId_potId: wish }, create: wish, update: {} });
  res.status(204).end();
});

app.delete("/wishes/:potId", async (req, res) => {
  const customer = await signedIn(req);
  await prisma.wish.deleteMany({
    where: { customerId: customer.id, potId: idFrom(req, "potId") },
  });
  res.status(204).end();
});

/** What a customer has paid for, newest first. */
app.get("/invoices", async (req, res) => {
  const customer = await signedIn(req);
  const invoices = await prisma.invoice.findMany({
    where: { customerId: customer.id },
    orderBy: { paidAt: "desc" },
    take: 100,
    select: { id: true, number: true, totalCents: true, paidAt: true },
  });
  res.json({ invoices });
});

app.get("/invoices/:id", async (req, res) => {
  const customer = await signedIn(req);
  const invoice = await prisma.invoice.findFirst({
    where: { id: idFrom(req, "id"), customerId: customer.id },
    select: {
      number: true,
      billedTo: true,
      address: true,
      totalCents: true,
      paidAt: true,
      lines: { orderBy: { position: "asc" }, select: { description: true, cents: true } },
    },
  });
  if (!invoice) throw new Refusal(404, "invoice");
  res.json(invoice);
});

const billingForm = z.object({
  billedTo: z.string().trim().min(1).max(120),
  address: z.string().trim().min(5).max(400),
});

app.put("/billing-profile", async (req, res) => {
  const customer = await signedIn(req);
  const form = billingForm.safeParse(req.body);
  if (!form.success) throw new Refusal(400, "form");
  await prisma.billingProfile.upsert({
    where: { customerId: customer.id },
    create: { customerId: customer.id, ...form.data },
    update: form.data,
  });
  res.status(204).end();
});

const goodbyeForm = z.object({ email: z.string() });

/** "Close my account". The page asks for the email address once more. */
app.delete("/account", async (req, res) => {
  const customer = await signedIn(req);
  const form = goodbyeForm.safeParse(req.body);
  if (!form.success || form.data.email.trim().toLowerCase() !== customer.email.toLowerCase()) {
    throw new Refusal(400, "email");
  }
  await prisma.customer.delete({ where: { id: customer.id } });
  res.clearCookie("__Host-studio", { path: "/", secure: true, httpOnly: true, sameSite: "lax" });
  res.status(204).end();
});

app.use((error: unknown, req: Request, res: Response, _next: NextFunction) => {
  if (error instanceof Refusal) {
    res.status(error.status).json({ problem: error.problem });
    return;
  }
  const kind = error instanceof Error ? error.name : "unknown";
  console.error("request failed", req.method, req.path, kind);
  res.status(500).json({ problem: "server" });
});

const server = app.listen(settings.PORT);

process.on("SIGTERM", () => {
  server.close(() => void prisma.$disconnect());
});
