"""Class packs, paying for a held booking by card, and refunds of unused packs."""

from fastapi import APIRouter, Depends, HTTPException
from pydantic import BaseModel

from app.deps import current_member, get_conn
from app.services import billing, paylane

router = APIRouter(prefix="/payments", tags=["payments"])


class PackChoice(BaseModel):
    pack_id: int


@router.get("/packs")
def packs(conn=Depends(get_conn)):
    return conn.execute(
        "SELECT id, name, credits, price_cents FROM packs WHERE active ORDER BY credits"
    ).fetchall()


@router.post("/packs", status_code=201)
def buy_pack(body: PackChoice, member=Depends(current_member), conn=Depends(get_conn)):
    pack = conn.execute(
        "SELECT id, name, credits, price_cents FROM packs WHERE id = %s AND active",
        (body.pack_id,),
    ).fetchone()
    if pack is None:
        raise HTTPException(404, "This pack is not on sale.")
    if not member["paylane_customer"]:
        raise HTTPException(409, "Add a card to your account first.")
    try:
        purchase = billing.buy_pack(conn, member, pack)
    except paylane.PaylaneError as exc:
        if exc.declined:
            raise HTTPException(402, "Your card was declined.") from exc
        raise
    return purchase


@router.post("/bookings/{booking_id}/checkout")
def checkout(booking_id: int, member=Depends(current_member), conn=Depends(get_conn)):
    booking = conn.execute(
        "SELECT b.id, c.title, c.price_cents FROM bookings b JOIN classes c ON c.id = b.class_id"
        " WHERE b.id = %s AND b.member_id = %s AND b.status = 'held' AND b.hold_until > now()",
        (booking_id, member["id"]),
    ).fetchone()
    if booking is None:
        raise HTTPException(409, "This hold has ended. Book the class again.")
    # Without the payment page there is nothing to pay with, so its failure is the answer.
    session = paylane.create_checkout(
        amount_cents=booking["price_cents"],
        description=booking["title"],
        metadata={"booking_id": str(booking["id"])},
        key=f"checkout-booking-{booking['id']}",
    )
    return {"url": session["url"]}


@router.post("/purchases/{purchase_id}/refund")
def refund_pack(purchase_id: int, member=Depends(current_member), conn=Depends(get_conn)):
    purchase = conn.execute(
        "SELECT id, member_id, amount_cents, credits, status, paylane_charge_id FROM purchases"
        " WHERE id = %s AND member_id = %s",
        (purchase_id, member["id"]),
    ).fetchone()
    if purchase is None:
        raise HTTPException(404, "Purchase not found.")
    with conn.transaction():
        taken = conn.execute(
            "UPDATE members SET credits = credits - %s WHERE id = %s AND credits >= %s",
            (purchase["credits"], member["id"], purchase["credits"]),
        ).rowcount
        if taken == 0:
            raise HTTPException(409, "Some credits of this pack are used, so it cannot be refunded.")
        claimed = conn.execute(
            "UPDATE purchases SET status = 'refund_requested', updated_at = now()"
            " WHERE id = %s AND status = 'paid'",
            (purchase_id,),
        ).rowcount
        if claimed == 0:
            raise HTTPException(409, "This purchase is already refunded.")
    refund = paylane.refund(
        purchase["paylane_charge_id"], purchase["amount_cents"], key=f"refund-purchase-{purchase_id}"
    )
    # The purchase, its refund row and the credit log are written in one step.
    with conn.transaction():
        conn.execute(
            "UPDATE purchases SET status = 'refunded', refunded_at = now()"
            " WHERE id = %s AND status = 'refund_requested'",
            (purchase_id,),
        )
        conn.execute(
            "INSERT INTO refunds (purchase_id, amount_cents, paylane_refund_id) VALUES (%s, %s, %s)",
            (purchase_id, purchase["amount_cents"], refund["id"]),
        )
        conn.execute(
            "INSERT INTO credit_log (member_id, change, reason) VALUES (%s, %s, %s)",
            (member["id"], -purchase["credits"], f"refund of purchase {purchase_id}"),
        )
    return {"status": "refunded"}
