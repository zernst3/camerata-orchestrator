import { db } from "../lib/db";
import type { Page } from "../routes/tasks";

export function listTasks(page: Page) {
  return db.task.findMany({ select: { id: true, title: true }, take: page.limit });
}

export function countTasks() {
  return db.task.count();
}

export function addTask(title: string) {
  return db.task.create({ data: { title }, select: { id: true } });
}
