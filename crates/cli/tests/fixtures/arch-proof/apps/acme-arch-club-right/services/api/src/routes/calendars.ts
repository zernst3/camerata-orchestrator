import { Router } from "express";
import { z } from "zod";
import { one, run } from "../db.js";
import { publicAddress } from "../lib/public-address.js";
import { Refusal } from "../lib/refusal.js";
import { memberOf } from "../middleware/session.js";

const LONGEST_FEED = 500_000;

/** The days with an entry in an iCalendar text, each once. */
function busyDays(feed: string): string[] {
  const days = new Set<string>();
  for (const match of feed.matchAll(/^DTSTART[^:\r\n]*:(\d{4})(\d{2})(\d{2})/gm)) {
    days.add(`${match[1]}-${match[2]}-${match[3]}`);
  }
  return [...days].sort().slice(-400);
}

export const calendarRoutes = Router();

calendarRoutes.get("/", async (_req, res) => {
  const calendar = await one("select feed_url, busy, checked_at from calendars where member_id = $1", [
    memberOf(res).id,
  ]);
  res.json({ calendar });
});

/** Connects a member's own calendar, so that the course list can show what fits. */
calendarRoutes.put("/", async (req, res) => {
  const { address } = z.object({ address: z.string().url().startsWith("https://").max(2_000) }).parse(req.body);
  const feed = await fetch(await publicAddress(address), { redirect: "error", signal: AbortSignal.timeout(8_000) });
  if (!feed.ok) throw new Refusal(400, "We could not read this calendar.");
  let text = "";
  const decoder = new TextDecoder();
  for await (const part of feed.body ?? []) {
    text += decoder.decode(part, { stream: true });
    if (text.length > LONGEST_FEED) throw new Refusal(400, "This calendar is too large.");
  }
  await run(
    `insert into calendars (member_id, feed_url, busy, checked_at) values ($1, $2, $3, now())
     on conflict (member_id) do update
       set feed_url = excluded.feed_url, busy = excluded.busy, checked_at = excluded.checked_at`,
    [memberOf(res).id, address, JSON.stringify(busyDays(text))],
  );
  res.status(204).end();
});

calendarRoutes.delete("/", async (_req, res) => {
  await run("delete from calendars where member_id = $1", [memberOf(res).id]);
  res.status(204).end();
});
