import { createHash } from "node:crypto";

import { createMiddleware } from "@tanstack/react-start";
import { getCookie, setResponseHeader } from "@tanstack/react-start/server";
import { and, eq, gt } from "drizzle-orm";
import { drizzle, type NodePgDatabase } from "drizzle-orm/node-postgres";

import { guideSessions } from "./schema";

let connected: NodePgDatabase | undefined;

export function db() {
  connected ??= drizzle(process.env.DATABASE_URL ?? "");
  return connected;
}

/** Waits for a query and keeps the words of the database on the server. */
export async function answer<T>(query: PromiseLike<T>): Promise<T> {
  try {
    return await query;
  } catch (error) {
    const cause = (error as { cause?: { code?: string } }).cause;
    console.error("query failed", cause?.code ?? "no code");
    throw new Error("The walks are not available right now. Please try again.");
  }
}

export const guideOnly = createMiddleware({ type: "function" }).server(async ({ next }) => {
  const token = getCookie("__Host-guide") ?? "";
  const [session] = await answer(
    db()
      .select({ guideId: guideSessions.guideId })
      .from(guideSessions)
      .where(
        and(
          eq(guideSessions.tokenHash, createHash("sha256").update(token).digest("hex")),
          gt(guideSessions.expiresAt, new Date()),
        ),
      ),
  );
  if (!session) throw new Error("Please sign in first.");
  setResponseHeader("cache-control", "private, no-store");
  return next({ context: session });
});
