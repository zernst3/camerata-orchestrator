"""Bookings of the potter's wheels and the deposit that comes with them."""

import sqlite3
from datetime import datetime, timedelta

from kilnhouse import outside

FULL_REFUND_BEFORE = timedelta(hours=48)


class NothingToCancel(Exception):
    """The booking does not exist or was cancelled before."""


def refund_for(deposit_cents: int, starts_at: datetime, now: datetime) -> int:
    """All of the deposit until two days before the session, half of it until it starts."""
    if now >= starts_at:
        return 0
    if starts_at - now >= FULL_REFUND_BEFORE:
        return deposit_cents
    return deposit_cents // 2


def cancel_booking(db: sqlite3.Connection, booking_id: int, now: datetime) -> int:
    """Cancel a booking and return the cents that go back to the maker."""
    row = db.execute(
        """SELECT deposit_cents, payment_intent, starts_at FROM wheel_bookings
            WHERE id = ? AND cancelled_at IS NULL""",
        (booking_id,),
    ).fetchone()
    if row is None:
        raise NothingToCancel(booking_id)
    deposit_cents, payment_intent, starts_at = row
    cents = refund_for(deposit_cents, datetime.fromisoformat(starts_at), now)
    # Stripe knows the booking by its key, so a second try after an error pays nothing twice.
    if cents > 0:
        outside.refund_deposit(payment_intent, cents, booking_id)
    with db:
        db.execute(
            "UPDATE wheel_bookings SET cancelled_at = ?, refunded_cents = ? WHERE id = ?",
            (now.isoformat(), cents, booking_id),
        )
    return cents
