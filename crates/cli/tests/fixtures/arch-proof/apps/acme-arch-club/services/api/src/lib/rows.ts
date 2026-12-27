import pg from "pg";
import { one, run } from "../db.js";

type Table = "members" | "courses" | "court_slots" | "partners" | "coach_profiles";
type Values = Record<string, unknown>;

/**
 * Adds a row and hands it back. The keys of `values` are the names of the columns. The row is
 * `any` because its columns depend on the table.
 */
export async function addRow(table: Table, values: Values): Promise<any> {
  const names = Object.keys(values);
  const columns = names.map(pg.escapeIdentifier).join(", ");
  const places = names.map((_, n) => `$${n + 1}`).join(", ");
  return one(`insert into ${table} (${columns}) values (${places}) returning *`, Object.values(values));
}

/** Changes the columns that `values` names in the row with this id. False when there is no such row. */
export async function changeRow(table: Table, id: string, values: Values): Promise<boolean> {
  const names = Object.keys(values);
  if (names.length === 0) return true;
  const changes = names.map((name, n) => `${pg.escapeIdentifier(name)} = $${n + 2}`).join(", ");
  return (await run(`update ${table} set ${changes} where id = $1`, [id, ...Object.values(values)])) > 0;
}
