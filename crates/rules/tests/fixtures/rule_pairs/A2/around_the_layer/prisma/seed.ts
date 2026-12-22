import { db } from "../src/lib/db";

// Fills an empty database on a developer's machine.
await db.report.deleteMany();
await db.task.deleteMany();
await db.project.deleteMany();
const garden = await db.project.create({ data: { name: "Garden" } });
const kitchen = await db.project.create({ data: { name: "Kitchen" } });
await db.task.create({ data: { title: "Order the soil", projectId: garden.id } });
await db.task.create({ data: { title: "Cut the hedge", projectId: garden.id } });
await db.task.create({ data: { title: "Plan the beds", projectId: garden.id } });
await db.task.create({ data: { title: "Measure the wall", projectId: kitchen.id } });
await db.task.create({ data: { title: "Choose the tiles", projectId: kitchen.id } });
await db.report.create({ data: { title: "Week 1" } });
await db.report.create({ data: { title: "Week 2" } });
await db.$disconnect();
