import { many, run } from "../db.js";
import { sendMail } from "../lib/mailer.js";

/**
 * Sends the newsletters that the office has handed over. Each receipt is written when its mail is
 * out, so a run that stops halfway goes on where it was.
 */
export async function sendNewsletters(): Promise<void> {
  const letters = await many("select id, subject, body from newsletters where state = 'queued' limit 3");
  for (const letter of letters) {
    const readers = await many(
      `select m.id, m.email from members m
        where m.newsletter
          and not exists (
            select 1 from newsletter_receipts r where r.newsletter_id = $1 and r.member_id = m.id
          )`,
      [letter.id],
    );
    const send = async (reader: { id: string; email: string }) => {
      await sendMail({
        to: reader.email,
        subject: letter.subject,
        body: letter.body,
        key: `${letter.id}-${reader.id}`,
      });
      await run("insert into newsletter_receipts (newsletter_id, member_id) values ($1, $2) on conflict do nothing", [
        letter.id,
        reader.id,
      ]);
    };

    let failed = 0;
    for (let n = 0; n < readers.length; n += 20) {
      const sent = await Promise.allSettled(readers.slice(n, n + 20).map(send));
      failed += sent.filter((one) => one.status === "rejected").length;
    }
    if (failed === 0) await run("update newsletters set state = 'sent' where id = $1", [letter.id]);
    else console.error(`newsletter ${letter.id}: ${failed} mails are still to be sent`);
  }
}
