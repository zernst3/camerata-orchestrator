import { Router } from "express";
import { z } from "zod";
import { many, one, run } from "../db.js";
import { askAgain } from "../lib/ask-again.js";
import { openDoor } from "../lib/door.js";
import { Refusal, found } from "../lib/refusal.js";
import { addRow } from "../lib/rows.js";
import { openStream, sendEvent } from "../lib/streams.js";
import { memberOf } from "../middleware/session.js";

const Id = z.string().uuid();
const Day = z.string().date();
const Time = z.string().regex(/^([01]\d|2[0-3]):00$/);
const Hours = z.coerce.number().int().min(1).max(3);

export const courtRoutes = Router();

/** The courts that are free at a time. */
courtRoutes.get("/free", async (req, res) => {
  const wish = z.object({ day: Day, from: Time, hours: Hours.default(1) }).parse(req.query);
  const courts = await many("select id, name from free_courts(day => $1, start_at => $2, hours => $3)", [
    wish.day,
    wish.from,
    wish.hours,
  ]);
  res.json({ courts });
});

courtRoutes.get("/slots/mine", async (_req, res) => {
  const slots = await many(
    `select s.id, c.name as court, s.play_on::text as play_on, s.start_at, s.hours
       from court_slots s join courts c on c.id = s.court_id
      where s.member_id = $1 and s.play_on >= current_date
      order by s.play_on, s.start_at limit 50`,
    [memberOf(res).id],
  );
  res.json({ slots });
});

courtRoutes.post("/slots", async (req, res) => {
  const wish = z.object({ courtId: Id, day: Day, from: Time, hours: Hours }).parse(req.body);
  const isOpen = await one(
    `select 1 from courts
      where id = $1 and $3::time >= opens_at
        and $2::date + $3::time + make_interval(hours => $4) <= $2::date + closes_at
        and not exists (select 1 from closing_days where day = $2::date)`,
    [wish.courtId, wish.day, wish.from, wish.hours],
  );
  if (!isOpen) throw new Refusal(409, "The court is closed at this time.");
  const slot = await addRow("court_slots", {
    court_id: wish.courtId,
    member_id: memberOf(res).id,
    play_on: wish.day,
    start_at: wish.from,
    hours: wish.hours,
  }).catch((err: { code?: string }) => {
    if (err.code === "23505" || err.code === "23P01") throw new Refusal(409, "Somebody was faster. Please pick another time.");
    throw err;
  });
  res.status(201).json({ id: slot.id });
});

courtRoutes.delete("/slots/:id", async (req, res) => {
  const gone = await run("delete from court_slots where id = $1 and member_id = $2 and play_on >= current_date", [
    Id.parse(req.params.id),
    memberOf(res).id,
  ]);
  if (gone === 0) throw new Refusal(404, "This time is not yours or is over.");
  res.status(204).end();
});

/** Opens the door for the person whose hour it is. */
courtRoutes.post("/slots/:id/door", async (req, res) => {
  const slot = found(
    await one(
      `select court_id from court_slots
        where id = $1 and member_id = $2
          and localtimestamp between play_on + start_at - interval '10 minutes'
              and play_on + start_at + make_interval(hours => hours)`,
      [Id.parse(req.params.id), memberOf(res).id],
    ),
    "It is not your time yet.",
  );
  const answer = await openDoor(slot.court_id);
  if (!answer.ok) throw new Refusal(502, "The door did not open. Please call the front desk.");
  res.json({ message: "The door is open for ten minutes." });
});

/** Who plays where right now, for the screen in the hall. */
courtRoutes.get("/now", async (req, res) => {
  openStream(res);
  const gone = new AbortController();
  res.on("close", () => gone.abort());
  await askAgain(
    5_000,
    () =>
      many(
        `select c.name as court, m.name as member
           from court_slots s join courts c on c.id = s.court_id join members m on m.id = s.member_id
          where localtimestamp between s.play_on + s.start_at
                and s.play_on + s.start_at + make_interval(hours => s.hours)
          order by c.name limit 40`,
      ),
    (players) => sendEvent(res, "players", players),
    gone.signal,
  );
});
