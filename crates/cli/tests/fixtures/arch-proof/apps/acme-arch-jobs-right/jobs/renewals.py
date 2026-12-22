"""Monthly memberships: charge the ones that are due."""

import logging

from app.services import billing, outbox, paylane

log = logging.getLogger(__name__)

def run(conn) -> None:
    due = conn.execute(
        "SELECT s.id, s.member_id, s.price_cents, s.plan_name, s.renews_on, m.paylane_customer, m.email"
        " FROM memberships s JOIN members m ON m.id = s.member_id"
        " WHERE s.status = 'active' AND s.renews_on <= current_date"
        " AND m.paylane_customer IS NOT NULL ORDER BY s.id"
    ).fetchall()
    for membership in due:
        try:
            billing.charge_renewal(conn, membership)
        except paylane.PaylaneError as exc:
            # Paylane's own client already tried a few times; tomorrow's run tries again.
            log.warning("membership %s not charged: %s", membership["id"], exc)
            if exc.declined:
                with conn.transaction():
                    conn.execute(
                        "UPDATE memberships SET status = 'past_due' WHERE id = %s AND status = 'active'",
                        (membership["id"],),
                    )
                    outbox.email(
                        conn,
                        membership["email"],
                        "Your card was declined",
                        "We could not charge your card for your membership. Add a new card in your account.",
                    )
