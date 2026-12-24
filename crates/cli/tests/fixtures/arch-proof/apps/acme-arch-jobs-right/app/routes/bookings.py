"""Members book a place in a class, see their bookings and cancel them."""

from fastapi import APIRouter, Depends, HTTPException
from pydantic import BaseModel

from app.deps import current_member, get_conn
from app.repos import bookings as bookings_repo
from app.repos import classes as classes_repo
from app.services import outbox

router = APIRouter(prefix="/bookings", tags=["bookings"])

HOLD_MINUTES = 15


class NewBooking(BaseModel):
    class_id: int


@router.get("")
def my_bookings(member=Depends(current_member), conn=Depends(get_conn)):
    return bookings_repo.for_member(conn, member["id"])


@router.post("", status_code=201)
def book(body: NewBooking, member=Depends(current_member), conn=Depends(get_conn)):
    lesson = classes_repo.get(conn, body.class_id)
    if lesson is None or lesson["status"] != "scheduled":
        raise HTTPException(404, "This class is not open for booking.")
    if lesson["room_left"] < 1:
        raise HTTPException(409, "This class is full. Join the waiting list instead.")
    with conn.transaction():
        taken = conn.execute(
            "UPDATE classes SET room_left = room_left - 1"
            " WHERE id = %s AND status = 'scheduled' AND room_left > 0",
            (lesson["id"],),
        ).rowcount
        if taken == 0:
            raise HTTPException(409, "This class is full. Join the waiting list instead.")
        booking = conn.execute(
            "INSERT INTO bookings (member_id, class_id, status, hold_until)"
            " VALUES (%s, %s, 'held', now() + make_interval(mins => %s))"
            " RETURNING id, status, hold_until",
            (member["id"], lesson["id"], HOLD_MINUTES),
        ).fetchone()
        # Tracking is the worker's: a tracking outage never touches a booking.
        outbox.enqueue(conn, "track", {"member_id": member["id"], "event": "class_booked", "properties": {"class_id": lesson["id"]}})
    return booking


@router.post("/{booking_id}/pay-with-credit")
def pay_with_credit(booking_id: int, member=Depends(current_member), conn=Depends(get_conn)):
    with conn.transaction():
        used = conn.execute(
            "UPDATE members SET credits = credits - 1 WHERE id = %s AND credits > 0",
            (member["id"],),
        ).rowcount
        if used == 0:
            raise HTTPException(402, "You have no class credits left. Buy a pack or pay by card.")
        paid = conn.execute(
            "UPDATE bookings SET status = 'paid', paid_with = 'credit', updated_at = now()"
            " WHERE id = %s AND member_id = %s AND status = 'held' AND hold_until > now()",
            (booking_id, member["id"]),
        ).rowcount
        if paid == 0:
            raise HTTPException(409, "This hold has ended. Book the class again.")
        conn.execute(
            "INSERT INTO credit_log (member_id, change, reason) VALUES (%s, -1, %s)",
            (member["id"], f"booking {booking_id}"),
        )
    return {"status": "paid"}


@router.post("/{booking_id}/cancel")
def cancel(booking_id: int, member=Depends(current_member), conn=Depends(get_conn)):
    booking = bookings_repo.get_for_member(conn, booking_id, member["id"])
    if booking is None:
        raise HTTPException(404, "Booking not found.")
    if booking["status"] not in ("held", "paid"):
        raise HTTPException(409, "This booking can no longer be cancelled.")
    with conn.transaction():
        changed = conn.execute(
            "UPDATE bookings SET status = 'cancelled', cancelled_at = now(), updated_at = now()"
            " WHERE id = %s AND status = %s",
            (booking_id, booking["status"]),
        ).rowcount
        if changed == 0:
            raise HTTPException(409, "This booking changed meanwhile. Reload and try again.")
        conn.execute(
            "UPDATE classes SET room_left = room_left + 1 WHERE id = %s", (booking["class_id"],)
        )
        # A paid place comes back as a credit, whether it was paid with a credit or by card.
        if booking["status"] == "paid":
            conn.execute(
                "UPDATE members SET credits = credits + 1 WHERE id = %s", (booking["member_id"],)
            )
            conn.execute(
                "INSERT INTO credit_log (member_id, change, reason) VALUES (%s, 1, %s)",
                (booking["member_id"], f"cancelled booking {booking_id}"),
            )
    return {"status": "cancelled"}


@router.post("/waitlist/{class_id}", status_code=201)
def join_waitlist(class_id: int, member=Depends(current_member), conn=Depends(get_conn)):
    row = conn.execute(
        "INSERT INTO waitlist (member_id, class_id) VALUES (%s, %s)"
        " ON CONFLICT (member_id, class_id) DO NOTHING RETURNING id",
        (member["id"], class_id),
    ).fetchone()
    return {"waiting": True, "new": row is not None}
