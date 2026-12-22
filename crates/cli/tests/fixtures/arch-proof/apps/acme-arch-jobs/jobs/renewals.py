"""Monthly memberships: charge the ones that are due."""

import logging
import time

from app.services import billing, paylane

log = logging.getLogger(__name__)

RETRY_SECONDS = 60


def run(conn) -> None:
    due = conn.execute(
        "SELECT s.id, s.member_id, s.price_cents, s.plan_name, m.paylane_customer"
        " FROM memberships s JOIN members m ON m.id = s.member_id"
        " WHERE s.status = 'active' AND s.renews_on <= current_date"
        " AND m.paylane_customer IS NOT NULL ORDER BY s.id"
    ).fetchall()
    for membership in due:
        while True:
            try:
                billing.charge_renewal(conn, membership)
                break
            except paylane.PaylaneError as exc:
                log.warning("membership %s not charged yet (%s), trying again", membership["id"], exc)
                time.sleep(RETRY_SECONDS)
