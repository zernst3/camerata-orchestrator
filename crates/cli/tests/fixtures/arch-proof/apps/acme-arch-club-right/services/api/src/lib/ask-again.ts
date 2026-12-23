import { setTimeout as pause } from "node:timers/promises";

/** Asks for news every `ms` and tells each answer, from the first one on, until `ended` says so. */
export async function askAgain<T>(
  ms: number,
  ask: () => Promise<T>,
  tell: (news: T) => void,
  ended: AbortSignal,
): Promise<void> {
  while (!ended.aborted) {
    tell(await ask());
    await pause(ms, undefined, { signal: ended }).catch(() => undefined);
  }
}
