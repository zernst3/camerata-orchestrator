import { db } from "../lib/db";

export function listProjects() {
  return db.project.findMany({ select: { id: true, name: true }, take: 50 });
}

export function addProject(name: string) {
  return db.project.create({ data: { name }, select: { id: true } });
}
