import { Router } from "express";
import { z } from "zod";
import { memberOf, requireRole } from "../middleware/session.js";
import { frontDesk } from "../services/front-desk.js";

const Id = z.string().uuid();
const Line = z.string().trim().min(1).max(300);

export const deskRoutes = Router();

deskRoutes.use(requireRole("coach", "office"));
deskRoutes.use((_req, res, next) => {
  frontDesk.startWith(memberOf(res));
  next();
});

deskRoutes.get("/lockers", async (_req, res) => {
  const [free, loans] = await Promise.all([frontDesk.freeLockers(), frontDesk.openLoans()]);
  res.json({ free, loans });
});

deskRoutes.post("/lockers", async (req, res) => {
  const loan = z.object({ member: Id, locker: z.number().int() }).parse(req.body);
  res.status(201).json({ id: await frontDesk.lendKey(loan.member, loan.locker) });
});

deskRoutes.post("/lockers/:id/back", async (req, res) => {
  await frontDesk.takeKeyBack(Id.parse(req.params.id));
  res.status(204).end();
});

deskRoutes.get("/articles", (_req, res) => {
  res.json({ articles: frontDesk.articles() });
});

deskRoutes.post("/sales", async (req, res) => {
  const sale = z.object({ member: Id, article: Line }).parse(req.body);
  res.status(201).json(await frontDesk.sell(sale.member, sale.article));
});

deskRoutes.get("/sales/today", async (_req, res) => {
  res.json({ sales: await frontDesk.salesOfToday() });
});

deskRoutes.get("/found", async (_req, res) => {
  res.json({ things: await frontDesk.foundThings() });
});

deskRoutes.post("/found", async (req, res) => {
  const thing = z.object({ what: Line, where: Line }).parse(req.body);
  res.status(201).json({ id: await frontDesk.keepFound(thing.what, thing.where) });
});

deskRoutes.post("/found/:id/owner", async (req, res) => {
  const { member, here } = z.object({ member: Id, here: z.boolean() }).parse(req.body);
  const thing = Id.parse(req.params.id);
  await (here ? frontDesk.handOver(thing, member) : frontDesk.tellOwner(thing, member));
  res.status(204).end();
});

deskRoutes.get("/notes", async (_req, res) => {
  res.json({ notes: await frontDesk.notes() });
});

deskRoutes.post("/notes", async (req, res) => {
  const { body } = z.object({ body: Line }).parse(req.body);
  await frontDesk.note(body);
  res.status(204).end();
});
