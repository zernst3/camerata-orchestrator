import { many, run } from "../db.js";
import { leadsOutside } from "../lib/public-address.js";

const MOST_TRIES = 5;

/** Tells the programs of the members what is new. Each of them gets a small JSON text. */
export async function sendDeliveries(): Promise<void> {
  const waiting = await many(
    `select d.id, d.payload, d.tries, p.target_url
       from deliveries d join partners p on p.id = d.partner_id
      where d.state = 'waiting' and d.created_at < now() - make_interval(mins => d.tries * d.tries)
      order by d.created_at limit 40`,
  );
  for (const delivery of waiting) {
    try {
      if (!(await leadsOutside(delivery.target_url))) throw new Error("the address leads to a private machine");
      const res = await fetch(delivery.target_url, {
        method: "POST",
        headers: { "Content-Type": "application/json", "X-Delivery": delivery.id },
        body: JSON.stringify(delivery.payload),
        redirect: "error",
        signal: AbortSignal.timeout(8_000),
      });
      if (!res.ok) throw new Error(`status ${res.status}`);
      await run("update deliveries set state = 'done' where id = $1", [delivery.id]);
    } catch (err) {
      console.error(`delivery ${delivery.id} did not arrive`, err);
      const state = delivery.tries + 1 >= MOST_TRIES ? "failed" : "waiting";
      await run("update deliveries set tries = tries + 1, state = $2 where id = $1", [delivery.id, state]);
    }
  }
}
