import { setTimeout as pause } from "node:timers/promises";

/** Asks for news every `ms` and tells each answer, from the first one on. */
export async function askAgain<T>(ms: number, ask: () => Promise<T>, tell: (news: T) => void): Promise<void> {
  for (;;) {
    tell(await ask());
    await pause(ms);
  }
}
