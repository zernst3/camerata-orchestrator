import { createHash } from "node:crypto";

import { createMiddleware } from "@tanstack/react-start";
import { getCookie, setResponseHeader } from "@tanstack/react-start/server";
import { and, eq, gt } from "drizzle-orm";
import { drizzle, type NodePgDatabase } from "drizzle-orm/node-postgres";

import { members, sessions } from "./schema";

let connected: NodePgDatabase | undefined;

export function db() {
  connected ??= drizzle(process.env.DATABASE_URL ?? "");
  return connected;
}

/** Waits for a query. What went wrong in the database is logged by its code and not passed on. */
export async function answer<T>(query: PromiseLike<T>): Promise<T> {
  try {
    return await query;
  } catch (error) {
    const cause = (error as { cause?: { code?: string } }).cause;
    console.error("query failed", cause?.code ?? "no code");
    throw new Error("The society's book is closed right now. Please try again.");
  }
}

export const memberOnly = createMiddleware({ type: "function" }).server(async ({ next }) => {
  const token = getCookie("__Host-allotment") ?? "";
  const [member] = await answer(
    db()
      .select({ id: members.id, role: members.role })
      .from(sessions)
      .innerJoin(members, eq(members.id, sessions.memberId))
      .where(
        and(
          eq(sessions.tokenHash, createHash("sha256").update(token).digest("hex")),
          gt(sessions.expiresAt, new Date()),
        ),
      ),
  );
  if (!member) throw new Error("Please sign in first.");
  setResponseHeader("cache-control", "private, no-store");
  return next({ context: { member } });
});

export const stewardOnly = createMiddleware({ type: "function" })
  .middleware([memberOnly])
  .server(async ({ next, context }) => {
    if (context.member.role !== "steward") throw new Error("Only a steward can do this.");
    return next();
  });
