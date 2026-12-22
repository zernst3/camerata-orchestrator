import { db } from "./db";

interface Line {
  unitPriceCents: number;
  quantity: number;
}

function whole(value: number): number {
  if (!Number.isSafeInteger(value)) throw new RangeError(`${value} is not a whole number`);
  return value;
}

export function totalCents(lines: Line[]): number {
  return lines.reduce((sum, line) => sum + whole(line.unitPriceCents) * whole(line.quantity), 0);
}

export function isPaid(lines: Line[], paidCents: number): boolean {
  return totalCents(lines) === whole(paidCents);
}

export async function createOrders() {
  await db.query("create table orders (id uuid primary key, total_cents integer not null)");
}
