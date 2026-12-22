import { Router } from "express";
import { db } from "../lib/db";

export const projects = Router();

projects.get("/projects", async (_req, res) => {
  res.json(await db.project.findMany({ select: { id: true, name: true }, take: 50 }));
});
