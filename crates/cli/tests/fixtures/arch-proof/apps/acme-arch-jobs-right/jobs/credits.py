"""The monthly class credits of members on a plan with credits."""

import logging
from datetime import date

from app.services import credits, plans

log = logging.getLogger(__name__)


def run(conn) -> None:
    month = date.today().replace(day=1)
    members = conn.execute(
        "SELECT s.member_id, s.plan_code FROM memberships s"
        " WHERE s.status = 'active' AND s.plan_code <> 'unlimited' ORDER BY s.member_id"
    ).fetchall()
    for row in members:
        count = plans.monthly_credits(row["plan_code"])
        credits.grant(conn, row["member_id"], count, f"plan credits {month:%B %Y}", period=month)
    log.info("plan credits for %s given to %s members", f"{month:%B %Y}", len(members))
