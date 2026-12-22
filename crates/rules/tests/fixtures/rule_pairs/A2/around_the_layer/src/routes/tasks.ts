import { Router } from "express";
import { countTasks, listTasks } from "../repositories/tasks";

export type Page = { limit: number };

export const tasks = Router();

tasks.get("/tasks", async (_req, res) => {
  res.json({ count: await countTasks(), tasks: await listTasks({ limit: 50 }) });
});
