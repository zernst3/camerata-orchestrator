"""Charging members: class packs and monthly memberships."""

import logging
import uuid

from app.services import paylane

log = logging.getLogger(__name__)


def buy_pack(conn, member: dict, pack: dict) -> dict:
    """The purchase is written before the card is charged, with the key of the charge, so a charge
    whose answer is lost is found and settled by `finish_pending_purchases`."""
    key = f"pack-{member['id']}-{uuid.uuid4()}"
    purchase = conn.execute(
        "INSERT INTO purchases (member_id, pack_id, amount_cents, credits, status, charge_key)"
        " VALUES (%s, %s, %s, %s, 'pending', %s) RETURNING id, credits, amount_cents",
        (member["id"], pack["id"], pack["price_cents"], pack["credits"], key),
    ).fetchone()
    try:
        charge = paylane.charge(
            customer=member["paylane_customer"],
            amount_cents=pack["price_cents"],
            description=f"{pack['name']} class pack",
            key=key,
        )
    except paylane.PaylaneError as exc:
        if exc.declined:
            conn.execute("DELETE FROM purchases WHERE id = %s AND status = 'pending'", (purchase["id"],))
        raise
    settle_purchase(conn, purchase["id"], charge["id"])
    return purchase


def settle_purchase(conn, purchase_id: int, charge_id: str) -> None:
    """A charged purchase becomes paid and its credits are given, once."""
    with conn.transaction():
        purchase = conn.execute(
            "UPDATE purchases SET status = 'paid', paylane_charge_id = %s, updated_at = now()"
            " WHERE id = %s AND status = 'pending' RETURNING member_id, credits",
            (charge_id, purchase_id),
        ).fetchone()
        if purchase is None:
            return
        conn.execute(
            "UPDATE members SET credits = credits + %s WHERE id = %s",
            (purchase["credits"], purchase["member_id"]),
        )
        conn.execute(
            "INSERT INTO credit_log (member_id, change, reason) VALUES (%s, %s, %s)",
            (purchase["member_id"], purchase["credits"], f"purchase {purchase_id}"),
        )


def charge_renewal(conn, membership: dict) -> str | None:
    """Charges one month of a membership and moves its renewal date, once for each period however
    often the job runs: the period's payment row is written first, and the charge carries the
    period in its key, so Paylane answers a repeat with the first result."""
    period = membership["renews_on"]
    conn.execute(
        "INSERT INTO payments (member_id, membership_id, period, amount_cents, kind, status)"
        " VALUES (%s, %s, %s, %s, 'renewal', 'pending') ON CONFLICT DO NOTHING",
        (membership["member_id"], membership["id"], period, membership["price_cents"]),
    )
    payment = conn.execute(
        "SELECT id, status FROM payments"
        " WHERE membership_id = %s AND period = %s AND kind = 'renewal'",
        (membership["id"], period),
    ).fetchone()
    if payment["status"] == "charged":
        return None
    charge = paylane.charge(
        customer=membership["paylane_customer"],
        amount_cents=membership["price_cents"],
        description=f"{membership['plan_name']} membership",
        key=f"renewal-{membership['id']}-{period:%Y-%m-%d}",
    )
    with conn.transaction():
        conn.execute(
            "UPDATE payments SET status = 'charged', paylane_charge_id = %s WHERE id = %s",
            (charge["id"], payment["id"]),
        )
        conn.execute(
            "UPDATE memberships SET renews_on = renews_on + interval '1 month'"
            " WHERE id = %s AND renews_on = %s",
            (membership["id"], period),
        )
    log.info("membership %s charged (%s)", membership["id"], charge["id"])
    return charge["id"]


