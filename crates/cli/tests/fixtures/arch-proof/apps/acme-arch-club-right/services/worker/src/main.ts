import { setTimeout as pause } from "node:timers/promises";
import { pool } from "./db.js";
import { sendDeliveries } from "./jobs/deliveries.js";
import { fillSeats } from "./jobs/fill-seats.js";
import { listen, stopListening } from "./jobs/listen.js";
import { sendNewsletters } from "./jobs/newsletters.js";
import { sendOutbox } from "./jobs/outbox.js";
import { printLists } from "./jobs/print-lists.js";
import { remind } from "./jobs/reminders.js";
import { remindAgain } from "./jobs/reminders-again.js";
import { shipFigures } from "./jobs/ship-figures.js";
import { freeUnpaidSeats } from "./jobs/unpaid-seats.js";
import { writeVisits } from "./jobs/visits.js";
import { welcome } from "./jobs/welcome.js";

const MINUTE = 60_000;

interface Job {
  name: string;
  every: number;
  run: () => Promise<void>;
}

const jobs: Job[] = [
  { name: "outbox", every: MINUTE / 4, run: sendOutbox },
  { name: "welcome", every: 5 * MINUTE, run: welcome },
  { name: "deliveries", every: MINUTE, run: sendDeliveries },
  { name: "newsletters", every: MINUTE, run: sendNewsletters },
  { name: "print lists", every: MINUTE / 2, run: printLists },
  { name: "reminders", every: 30 * MINUTE, run: remind },
  { name: "reminders again", every: 60 * MINUTE, run: remindAgain },
  { name: "fill seats", every: 10 * MINUTE, run: fillSeats },
  { name: "unpaid seats", every: 60 * MINUTE, run: freeUnpaidSeats },
  { name: "visits", every: 24 * 60 * MINUTE, run: writeVisits },
  { name: "sign of life", every: 10 * MINUTE, run: async () => console.info("the worker is running") },
];

const stopping = new AbortController();
process.on("SIGTERM", () => stopping.abort());
process.on("SIGINT", () => stopping.abort());

/** One job after the other, each when its time has come. A job that fails is run again later. */
async function work(): Promise<void> {
  const due = new Map(jobs.map((job) => [job.name, 0]));
  while (!stopping.signal.aborted) {
    for (const job of jobs) {
      if (stopping.signal.aborted) break;
      if ((due.get(job.name) ?? 0) > Date.now()) continue;
      try {
        await job.run();
      } catch (err) {
        console.error(`job ${job.name} failed`, err);
      }
      due.set(job.name, Date.now() + job.every);
    }
    await pause(1_000, undefined, { signal: stopping.signal }).catch(() => undefined);
  }
}

await listen();
await Promise.all([work(), shipFigures(stopping.signal)]);
await stopListening();
await pool.end();
