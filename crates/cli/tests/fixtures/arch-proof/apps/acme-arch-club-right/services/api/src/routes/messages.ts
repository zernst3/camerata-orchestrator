import { Router } from "express";
import { z } from "zod";
import { many, one, together } from "../db.js";
import { Refusal } from "../lib/refusal.js";
import { memberOf } from "../middleware/session.js";

const Id = z.string().uuid();

export const messageRoutes = Router();

messageRoutes.get("/threads", async (_req, res) => {
  const me = memberOf(res).id;
  const threads = await many(
    `select id, last_message_at,
            case when first_id = $1 then second_name else first_name end as with_name,
            case when first_id = $1 then first_unread else second_unread end as unread
       from thread_list
      where first_id = $1 or second_id = $1
      order by last_message_at desc
      limit 50`,
    [me],
  );
  res.json({ threads });
});

messageRoutes.get("/threads/:id", async (req, res) => {
  const me = memberOf(res).id;
  const thread = await one("select id from threads where id = $1 and (first_member = $2 or second_member = $2)", [
    Id.parse(req.params.id),
    me,
  ]);
  if (!thread) throw new Refusal(404, "This conversation does not exist.");
  const messages = await together(async (tx) => {
    await tx.query("select thread_read($1, $2)", [thread.id, me]);
    const newest = await tx.query(
      `select id, from_member = $2 as mine, body, created_at
         from messages where thread_id = $1 order by created_at desc limit 100`,
      [thread.id, me],
    );
    return newest.rows;
  });
  res.json({ messages: messages.reverse() });
});

messageRoutes.post("/", async (req, res) => {
  const message = z.object({ to: Id, body: z.string().trim().min(1).max(4_000) }).parse(req.body);
  const me = memberOf(res).id;
  if (message.to === me) throw new Refusal(400, "This is your own account.");
  const receiver = await one("select id from members where id = $1", [message.to]);
  if (!receiver) throw new Refusal(404, "This member does not exist.");
  const sent = await one(
    `insert into messages (thread_id, from_member, to_member, body)
     values (thread_between($1, $2), $1, $2, $3) returning id`,
    [me, receiver.id, message.body],
  ).catch((err: { code?: string }) => {
    if (err.code === "P0001") throw new Refusal(403, "This member does not take messages from you.");
    throw err;
  });
  res.status(201).json({ id: sent.id });
});
