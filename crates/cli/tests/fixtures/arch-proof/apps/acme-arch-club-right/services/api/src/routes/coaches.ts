import { Router } from "express";
import { z } from "zod";
import { many, one, run } from "../db.js";
import { passAlong } from "../lib/pass-along.js";
import { found } from "../lib/refusal.js";
import { memberOf, requireRole } from "../middleware/session.js";

const Id = z.string().uuid();

export const coachRoutes = Router();

/** The page "Our coaches": a name and a line for each of them. */
coachRoutes.get("/", async (_req, res) => {
  const coaches = await many(
    `select p.member_id, p.headline, m.name
       from coach_profiles p join members m on m.id = p.member_id
      where m.role = 'coach'
      order by m.name
      limit 60`,
  );
  res.json({
    coaches: coaches.map((coach) => ({ id: coach.member_id, name: coach.name, headline: coach.headline })),
  });
});

coachRoutes.get("/:id", async (req, res) => {
  const coach = await one(
    `select m.id, m.name, coalesce(p.headline, '') as headline, coalesce(p.about, '') as about,
            (select count(*)::int from lessons l where l.coach_id = m.id and l.state = 'accepted') as lessons_given
       from members m left join coach_profiles p on p.member_id = m.id
      where m.id = $1 and m.role = 'coach'`,
    [Id.parse(req.params.id)],
  );
  res.json(found(coach, "This coach does not exist."));
});

coachRoutes.get("/:id/portrait", async (req, res) => {
  const coach = found(
    await one("select portrait, portrait_type from coach_profiles where member_id = $1 and portrait is not null", [
      Id.parse(req.params.id),
    ]),
    "There is no picture.",
  );
  res.set("Cache-Control", "private, max-age=3600").type(coach.portrait_type ?? "image/jpeg").send(coach.portrait);
});

/** The form "Tell a friend" on the page of a coach. */
coachRoutes.post("/:id/tell", async (req, res) => {
  const coach = found(
    await one("select id, name from members where id = $1 and role = 'coach'", [Id.parse(req.params.id)]),
    "This coach does not exist.",
  );
  await passAlong(req.body, { title: coach.name, path: `/coaches/${coach.id}` });
  res.status(204).end();
});

coachRoutes.put("/me", requireRole("coach"), async (req, res) => {
  const profile = z
    .object({ headline: z.string().trim().max(120), about: z.string().trim().max(4_000) })
    .parse(req.body);
  await run(
    `insert into coach_profiles (member_id, headline, about) values ($1, $2, $3)
     on conflict (member_id) do update
       set headline = excluded.headline, about = excluded.about, updated_at = now()`,
    [memberOf(res).id, profile.headline, profile.about],
  );
  res.status(204).end();
});
