import { setTimeout as pause } from "node:timers/promises";
import { config } from "../config.js";
import { waitingFigures } from "../lib/waiting-figures.js";

/** Sends one figure after the other. The service takes one each second and no more. */
export async function shipFigures(stop: AbortSignal): Promise<void> {
  while (!stop.aborted) {
    const next = waitingFigures[0];
    if (next) {
      try {
        const res = await fetch(new URL("/v1/figures", config.FIGURES_URL), {
          method: "POST",
          headers: { Authorization: `Bearer ${config.FIGURES_KEY}`, "Content-Type": "application/json" },
          body: JSON.stringify(next),
          signal: AbortSignal.timeout(5_000),
        });
        if (!res.ok) throw new Error(`the figures service answered ${res.status}`);
        waitingFigures.shift();
      } catch (err) {
        console.error("a figure was not sent", err);
        await pause(30_000, undefined, { signal: stop }).catch(() => undefined);
      }
    }
    await pause(1_000, undefined, { signal: stop }).catch(() => undefined);
  }
}
