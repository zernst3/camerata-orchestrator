import { Router } from "express";
import { db } from "../lib/db";
import { listProjects } from "../repositories/projects";

export const reports = Router();

reports.get("/reports", async (_req, res) => {
  const latest = await db.report.findMany({ select: { id: true, title: true }, take: 10 });
  res.json({ latest, projects: await listProjects() });
});
