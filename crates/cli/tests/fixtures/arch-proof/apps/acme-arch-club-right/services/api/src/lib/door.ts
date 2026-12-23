import { config } from "../config.js";

export interface DoorAnswer {
  ok: boolean;
  problem?: string;
}

/** Asks the lock of a court to open for ten minutes. A lock that does not answer is not an error here. */
export async function openDoor(courtId: string): Promise<DoorAnswer> {
  try {
    const res = await fetch(new URL(`/locks/${courtId}/open`, config.LOCKS_URL), {
      method: "POST",
      headers: { Authorization: `Bearer ${config.LOCKS_KEY}` },
      signal: AbortSignal.timeout(5_000),
    });
    return res.ok ? { ok: true } : { ok: false, problem: `status ${res.status}` };
  } catch (err) {
    return { ok: false, problem: err instanceof Error ? err.message : "unknown" };
  }
}
