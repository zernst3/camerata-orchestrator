import { Router } from "express";
import { z } from "zod";
import { many, one } from "../db.js";
import { queueMail } from "../lib/mail.js";
import { Refusal, found } from "../lib/refusal.js";
import { memberOf, requireRole } from "../middleware/session.js";

const Id = z.string().uuid();

/** Where to write to a member, or null when the account is gone. */
async function addressOf(memberId: string): Promise<string | null> {
  const member = await one("select email from members where id = $1", [memberId]);
  return member?.email ?? null;
}

export const lessonRoutes = Router();

/** Asks a coach for a private lesson. */
lessonRoutes.post("/", async (req, res) => {
  const wish = z.object({ coach: Id, wish: z.string().trim().max(500) }).parse(req.body);
  // Somebody who has stopped teaching can't be asked any more.
  const coach = found(await one("select id from members where id = $1 and role = 'coach'", [wish.coach]));
  const lesson = await one(
    "insert into lessons (coach_id, member_id, wish) values ($1, $2, $3) returning id",
    [coach.id, memberOf(res).id, wish.wish],
  );
  res.status(201).json({ id: lesson.id });
});

lessonRoutes.get("/asked", requireRole("coach"), async (_req, res) => {
  const lessons = await many(
    `select l.id, l.wish, m.name from lessons l join members m on m.id = l.member_id
      where l.coach_id = $1 and l.state = 'asked' order by l.created_at limit 50`,
    [memberOf(res).id],
  );
  res.json({ lessons });
});

/** The coach says yes, and the member gets a mail with the coach's address. */
lessonRoutes.post("/:id/accept", requireRole("coach"), async (req, res) => {
  const me = memberOf(res);
  const lesson = await one(
    `update lessons set state = 'accepted'
      where id = $1 and coach_id = $2 and state = 'asked'
      returning id, member_id`,
    [Id.parse(req.params.id), me.id],
  );
  if (!lesson) throw new Refusal(409, "This wish was answered already.");
  const address = await addressOf(lesson.member_id);
  if (address) {
    await queueMail({
      to: address,
      subject: "Your lesson",
      body: `${me.name} has time for you. Please write to ${me.email} to find a day.`,
    });
  }
  res.status(204).end();
});

lessonRoutes.post("/:id/decline", requireRole("coach"), async (req, res) => {
  const lesson = await one(
    "update lessons set state = 'declined' where id = $1 and coach_id = $2 and state = 'asked' returning member_id",
    [Id.parse(req.params.id), memberOf(res).id],
  );
  if (!lesson) throw new Refusal(409, "This wish was answered already.");
  const receiver = await addressOf(lesson.member_id);
  if (receiver) {
    await queueMail({ to: receiver, subject: "Your lesson", body: "The coach has no time at the moment." });
  }
  res.status(204).end();
});
