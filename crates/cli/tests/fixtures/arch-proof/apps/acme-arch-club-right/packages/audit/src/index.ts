import { AsyncLocalStorage } from "node:async_hooks";

interface Db {
  query(sql: string, params?: unknown[]): Promise<unknown>;
}

const actors = new AsyncLocalStorage<string>();

/** Says who acts from here on. The server calls it once it knows who is signed in. */
export function actingAs(memberId: string, next: () => void): void {
  actors.run(memberId, next);
}

/** Writes one line of the office's log: who did what to which record. */
export async function record(db: Db, action: string, subject: string): Promise<void> {
  await db.query("insert into audit_log (actor, action, subject) values ($1, $2, $3)", [
    actors.getStore() ?? null,
    action,
    subject,
  ]);
}
