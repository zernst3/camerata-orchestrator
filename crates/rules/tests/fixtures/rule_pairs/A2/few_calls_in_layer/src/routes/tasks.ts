import { Router } from "express";
import { db } from "../lib/db";
import { latestReports } from "../repositories/reports";

export type Page = { limit: number };

export const tasks = Router();

tasks.get("/tasks", async (_req, res) => {
  res.json(await db.task.findMany({ select: { id: true, title: true }, take: 50 }));
});

tasks.get("/tasks/count", async (_req, res) => {
  res.json({ count: await db.task.count() });
});

tasks.get("/reports", async (_req, res) => {
  res.json(await latestReports({ limit: 10 }));
});
