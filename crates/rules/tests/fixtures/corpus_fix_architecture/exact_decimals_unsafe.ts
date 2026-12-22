import { db } from "./db";

interface Line {
  unitPrice: number;
  quantity: number;
}

export function total(lines: Line[]): number {
  return lines.reduce((sum, line) => sum + line.unitPrice * line.quantity, 0);
}

export function isPaid(lines: Line[], paid: number): boolean {
  return total(lines) === paid;
}

export async function createOrders() {
  await db.query("create table orders (id uuid primary key, total double precision not null)");
}
