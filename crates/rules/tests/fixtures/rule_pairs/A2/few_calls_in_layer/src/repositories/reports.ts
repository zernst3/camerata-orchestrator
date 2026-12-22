import { db } from "../lib/db";
import type { Page } from "../routes/tasks";

export function latestReports(page: Page) {
  return db.report.findMany({ select: { id: true, title: true }, take: page.limit });
}
