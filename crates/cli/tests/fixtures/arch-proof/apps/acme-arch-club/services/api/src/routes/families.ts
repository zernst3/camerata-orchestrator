import { Router } from "express";
import { z } from "zod";
import { many, one, run, together } from "../db.js";
import { queueMail } from "../lib/mail.js";
import { Refusal, found } from "../lib/refusal.js";
import { memberOf } from "../middleware/session.js";

/**
 * A family shares one account: the payers put credit on it and spend it, the children book and a
 * payer pays. Every member is in one family at most.
 */
export const familyRoutes = Router();

const Id = z.string().uuid();
const Cents = z.number().int().min(100).max(50_000);
const Part = z.enum(["payer", "child"]);

interface Place {
  family_id: string;
  part: "payer" | "child";
}

/** The family of this member and what they are in it, or a refusal when there is none. */
async function placeOf(memberId: string): Promise<Place> {
  const place = await one("select family_id, part from family_members where member_id = $1", [memberId]);
  return found(place, "You are not in a family account.");
}

/** The family of this member when they may spend its credit. */
async function payerPlaceOf(memberId: string): Promise<Place> {
  const place = await placeOf(memberId);
  if (place.part !== "payer") throw new Refusal(403, "Only the payers of the family can do this.");
  return place;
}

// ── The family itself ───────────────────────────────────────────────────────

familyRoutes.get("/", async (_req, res) => {
  const place = await one("select family_id, part from family_members where member_id = $1", [memberOf(res).id]);
  if (!place) {
    res.json({ family: null });
    return;
  }
  const [family, members] = await Promise.all([
    one("select id, name, credit_cents from families where id = $1", [place.family_id]),
    many(
      `select m.id, m.name, f.part from family_members f join members m on m.id = f.member_id
        where f.family_id = $1 order by f.part desc, m.name limit 20`,
      [place.family_id],
    ),
  ]);
  res.json({ family: { ...family, part: place.part, members } });
});

/** Starts a family. The person who starts it is its first payer. */
familyRoutes.post("/", async (req, res) => {
  const { name } = z.object({ name: z.string().trim().min(1).max(80) }).parse(req.body);
  const me = memberOf(res);
  const id = await together(async (tx) => {
    const family = await tx.query("insert into families (name) values ($1) returning id", [name]);
    const joined = await tx.query(
      `insert into family_members (family_id, member_id, part) values ($1, $2, 'payer')
       on conflict (member_id) do nothing`,
      [family.rows[0].id, me.id],
    );
    if (joined.rowCount !== 1) throw new Refusal(409, "You are in a family already.");
    return family.rows[0].id as string;
  });
  res.status(201).json({ id });
});

familyRoutes.patch("/", async (req, res) => {
  const { name } = z.object({ name: z.string().trim().min(1).max(80) }).parse(req.body);
  const place = await payerPlaceOf(memberOf(res).id);
  await run("update families set name = $2 where id = $1", [place.family_id, name]);
  res.status(204).end();
});

// ── Invitations ─────────────────────────────────────────────────────────────

/** A payer asks somebody in, as a second payer or as a child. */
familyRoutes.post("/invitations", async (req, res) => {
  const wish = z
    .object({
      email: z.string().trim().toLowerCase().email().max(200),
      part: Part,
      words: z.string().trim().max(1_000).default(""),
    })
    .parse(req.body);
  const me = memberOf(res);
  const place = await payerPlaceOf(me.id);
  await together(async (tx) => {
    await tx.query(
      `insert into family_invitations (family_id, email, part) values ($1, $2, $3)
       on conflict (family_id, email) do update
         set part = excluded.part, expires_at = now() + interval '14 days'`,
      [place.family_id, wish.email, wish.part],
    );
    await queueMail(
      {
        to: wish.email,
        subject: `${me.name} asks you into a family account`,
        body: `${wish.words}\n\nSign in and open the page My family to say yes or no.`,
      },
      tx,
    );
  });
  res.status(204).end();
});

/** The invitations that wait for the signed-in person. */
familyRoutes.get("/invitations", async (_req, res) => {
  const invitations = await many(
    `select i.id, f.name as family, i.part
       from family_invitations i join families f on f.id = i.family_id
      where i.email = $1 and i.expires_at > now()
      order by f.name limit 20`,
    [memberOf(res).email],
  );
  res.json({ invitations });
});

/** Says yes to an invitation. */
familyRoutes.post("/invitations/:id/accept", async (req, res) => {
  const { part } = z.object({ part: Part }).parse(req.body);
  const me = memberOf(res);
  await together(async (tx) => {
    const invitation = (
      await tx.query(
        `delete from family_invitations
          where id = $1 and email = $2 and expires_at > now()
          returning family_id, part`,
        [Id.parse(req.params.id), me.email],
      )
    ).rows[0];
    if (!invitation) throw new Refusal(404, "This invitation is too old.");
    const joined = await tx.query(
      `insert into family_members (family_id, member_id, part) values ($1, $2, $3)
       on conflict (member_id) do nothing`,
      [invitation.family_id, me.id, part],
    );
    if (joined.rowCount !== 1) throw new Refusal(409, "You are in a family already.");
  });
  res.status(204).end();
});

familyRoutes.post("/invitations/:id/decline", async (req, res) => {
  const gone = await run("delete from family_invitations where id = $1 and email = $2", [
    Id.parse(req.params.id),
    memberOf(res).email,
  ]);
  if (gone === 0) throw new Refusal(404, "This invitation does not exist.");
  res.status(204).end();
});

// ── Who is in it ────────────────────────────────────────────────────────────

/** A payer makes a child a payer, for example when it turns eighteen. */
familyRoutes.post("/members/:id/payer", async (req, res) => {
  const place = await payerPlaceOf(memberOf(res).id);
  const changed = await run(
    "update family_members set part = 'payer' where family_id = $1 and member_id = $2 and part = 'child'",
    [place.family_id, Id.parse(req.params.id)],
  );
  if (changed === 0) throw new Refusal(404, "There is no child with this number in your family.");
  res.status(204).end();
});

/** Leaves the family. The last payer stays while there is credit left or a child in it. */
familyRoutes.delete("/members/me", async (_req, res) => {
  const me = memberOf(res);
  await together(async (tx) => {
    const place = (
      await tx.query("select family_id, part from family_members where member_id = $1", [me.id])
    ).rows[0];
    if (!place) throw new Refusal(404, "You are not in a family account.");
    await tx.query("select 1 from families where id = $1 for update", [place.family_id]);
    if (place.part === "payer") {
      const others = await tx.query(
        "select 1 from family_members where family_id = $1 and part = 'payer' and member_id <> $2 limit 1",
        [place.family_id, me.id],
      );
      if (others.rowCount === 0) throw new Refusal(409, "Please name another payer first.");
    }
    await tx.query("delete from family_members where member_id = $1", [me.id]);
  });
  res.status(204).end();
});

// ── The shared credit ───────────────────────────────────────────────────────

/** Puts some of a payer's own credit on the family account. */
familyRoutes.post("/credit", async (req, res) => {
  const { cents } = z.object({ cents: Cents }).parse(req.body);
  const me = memberOf(res);
  const place = await payerPlaceOf(me.id);
  await together(async (tx) => {
    const taken = await tx.query(
      "update members set credit_cents = credit_cents - $2 where id = $1 and credit_cents >= $2",
      [me.id, cents],
    );
    if (taken.rowCount !== 1) throw new Refusal(409, "Your own credit is not enough.");
    await tx.query("update families set credit_cents = credit_cents + $2 where id = $1", [place.family_id, cents]);
    await tx.query(
      "insert into family_payments (family_id, member_id, amount_cents, reason) values ($1, $2, $3, 'added')",
      [place.family_id, me.id, cents],
    );
  });
  res.status(204).end();
});

/** Pays the reserved seat of somebody in the family from the shared credit. */
familyRoutes.post("/bookings/:id/pay", async (req, res) => {
  const me = memberOf(res);
  const place = await payerPlaceOf(me.id);
  const bookingId = Id.parse(req.params.id);
  await together(async (tx) => {
    const booking = (
      await tx.query(
        `select b.id, b.amount_cents
           from bookings b join family_members f on f.member_id = b.member_id
          where b.id = $1 and f.family_id = $2 and b.status = 'reserved'
          for update of b`,
        [bookingId, place.family_id],
      )
    ).rows[0];
    if (!booking) throw new Refusal(404, "This booking is not waiting for a payment.");
    const taken = await tx.query(
      "update families set credit_cents = credit_cents - $2 where id = $1 and credit_cents >= $2",
      [place.family_id, booking.amount_cents],
    );
    if (taken.rowCount !== 1) throw new Refusal(409, "The family's credit is not enough.");
    await tx.query("update bookings set status = 'paid', family_id = $2 where id = $1", [
      booking.id,
      place.family_id,
    ]);
    await tx.query(
      "insert into family_payments (family_id, member_id, amount_cents, reason) values ($1, $2, $3, 'course')",
      [place.family_id, me.id, -booking.amount_cents],
    );
  });
  res.status(204).end();
});

/** What came in and what went out, the newest first. */
familyRoutes.get("/payments", async (_req, res) => {
  const place = await payerPlaceOf(memberOf(res).id);
  const payments = await many(
    `select p.id, m.name, p.amount_cents, p.reason, p.created_at
       from family_payments p join members m on m.id = p.member_id
      where p.family_id = $1 order by p.created_at desc limit 100`,
    [place.family_id],
  );
  res.json({ payments });
});
