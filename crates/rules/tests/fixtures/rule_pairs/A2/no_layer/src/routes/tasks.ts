import { Router } from "express";
import { db } from "../lib/db";

export const tasks = Router();

tasks.get("/tasks", async (_req, res) => {
  res.json(await db.task.findMany({ select: { id: true, title: true }, take: 50 }));
});
