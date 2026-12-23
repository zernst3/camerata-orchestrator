import { randomInt } from "node:crypto";
import { Router } from "express";
import { z } from "zod";
import { config } from "../config.js";
import { many, one, together } from "../db.js";
import { moveCredit } from "../lib/credit.js";
import { queueMail } from "../lib/mail.js";
import { Refusal } from "../lib/refusal.js";
import { memberOf } from "../middleware/session.js";

const LETTERS = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const newCode = () => Array.from({ length: 12 }, () => LETTERS[randomInt(LETTERS.length)]).join("");

export const giftRoutes = Router();

giftRoutes.get("/", async (_req, res) => {
  const cards = await many(
    `select id, code, receiver_email, amount_cents, paid_at is not null as paid
       from gift_cards where buyer_id = $1 order by created_at desc limit 50`,
    [memberOf(res).id],
  );
  res.json({ cards });
});

/** Buys a gift card. The buyer pays on Paylane's page and picks the amount here. */
giftRoutes.post("/", async (req, res) => {
  const gift = z
    .object({ receiver: z.string().trim().email().max(200), cents: z.number().int().min(1_000).max(50_000) })
    .parse(req.body);
  const card = await one(
    `insert into gift_cards (code, buyer_id, receiver_email, amount_cents)
     values ($1, $2, $3, $4) returning id, currency`,
    [newCode(), memberOf(res).id, gift.receiver, gift.cents],
  );
  const page = new URL("https://pay.paylane.example/l/club-gift");
  page.searchParams.set("client_reference_id", card.id);
  page.searchParams.set("amount", String(gift.cents));
  page.searchParams.set("return_url", `${config.SITE_URL}/gifts`);
  res.status(201).json({ url: page.toString() });
});

/** Gives some of one's own credit to another member. */
giftRoutes.post("/credit", async (req, res) => {
  const gift = z
    .object({ to: z.string().uuid(), cents: z.number().int().min(100).max(20_000) })
    .parse(req.body);
  const me = memberOf(res);
  if (gift.to === me.id) throw new Refusal(400, "This is your own account.");
  await together(async (tx) => {
    await moveCredit(tx, gift.to, me.id, gift.cents);
    const receiver = await tx.query("select email from members where id = $1", [gift.to]);
    if (receiver.rowCount !== 1) throw new Refusal(404, "This member does not exist.");
    await queueMail(
      { to: receiver.rows[0].email, subject: "A gift for you", body: `${me.name} has given you credit.` },
      tx,
    );
  });
  res.status(204).end();
});
