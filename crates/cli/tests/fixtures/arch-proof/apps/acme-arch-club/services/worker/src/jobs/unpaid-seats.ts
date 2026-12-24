import { together } from "../db.js";

/** A seat that was not paid within three days is free again. */
export async function freeUnpaidSeats(): Promise<void> {
  await together(async (tx) => {
    // Three days are enough, also over a weekend.
    const late = await tx.query(
      `update bookings b set status = 'cancelled', cancelled_at = now()
         from members m
        where b.status = 'reserved' and b.created_at < now() - interval '3 days' and m.id = b.member_id
        returning m.email`,
    );
    for (const { email } of late.rows) {
      await tx.query("insert into outbox (kind, receiver, subject, body) values ('mail', $1, $2, $3)", [
        email,
        "Your seat is free again",
        "We have not received your payment, so somebody else can have the seat now.",
      ]);
    }
  });
}
