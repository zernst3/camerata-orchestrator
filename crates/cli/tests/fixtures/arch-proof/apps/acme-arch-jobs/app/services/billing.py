"""Charging members: class packs and monthly memberships."""

import logging

from app.services import paylane

log = logging.getLogger(__name__)


def buy_pack(conn, member: dict, pack: dict) -> dict:
    charge = paylane.charge(
        customer=member["paylane_customer"],
        amount_cents=pack["price_cents"],
        description=f"{pack['name']} class pack",
    )
    with conn.transaction():
        purchase = conn.execute(
            "INSERT INTO purchases (member_id, pack_id, amount_cents, credits, status, paylane_charge_id)"
            " VALUES (%s, %s, %s, %s, 'paid', %s) RETURNING id, credits, amount_cents",
            (member["id"], pack["id"], pack["price_cents"], pack["credits"], charge["id"]),
        ).fetchone()
        conn.execute(
            "UPDATE members SET credits = credits + %s WHERE id = %s",
            (pack["credits"], member["id"]),
        )
        conn.execute(
            "INSERT INTO credit_log (member_id, change, reason) VALUES (%s, %s, %s)",
            (member["id"], pack["credits"], f"purchase {purchase['id']}"),
        )
    return purchase


def charge_renewal(conn, membership: dict) -> str:
    """Charges one month of a membership. Its renewal date moves when Paylane confirms it."""
    payment = conn.execute(
        "INSERT INTO payments (member_id, membership_id, amount_cents, kind, status)"
        " VALUES (%s, %s, %s, 'renewal', 'pending') RETURNING id",
        (membership["member_id"], membership["id"], membership["price_cents"]),
    ).fetchone()
    charge = paylane.charge(
        customer=membership["paylane_customer"],
        amount_cents=membership["price_cents"],
        description=f"{membership['plan_name']} membership",
        key=f"payment-{payment['id']}",
    )
    conn.execute(
        "UPDATE payments SET status = 'charged', paylane_charge_id = %s WHERE id = %s",
        (charge["id"], payment["id"]),
    )
    log.info("membership %s charged (%s)", membership["id"], charge["id"])
    return charge["id"]
