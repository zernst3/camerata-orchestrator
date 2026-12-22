"""Events from Paylane."""

import json
import logging

from fastapi import APIRouter, HTTPException, Request
from starlette.concurrency import run_in_threadpool

from app.db import connection
from app.repos import bookings as bookings_repo
from app.services import paylane

log = logging.getLogger(__name__)

router = APIRouter(prefix="/webhooks", tags=["webhooks"])


def _handle(event: dict) -> None:
    data = event["data"]
    metadata = data.get("metadata") or {}
    with connection() as conn, conn.transaction():
        first = conn.execute(
            "INSERT INTO webhook_events (id, kind) VALUES (%s, %s)"
            " ON CONFLICT (id) DO NOTHING RETURNING id",
            (event["id"], event["type"]),
        ).fetchone()
        if first is None:
            return
        if event["type"] == "checkout.completed" and metadata.get("booking_id"):
            booking_id = int(metadata["booking_id"])
            bookings_repo.set_status(conn, booking_id, "paid")
            conn.execute(
                "UPDATE bookings SET paid_with = 'card', paylane_charge_id = %s WHERE id = %s",
                (data["charge"], booking_id),
            )
        elif event["type"] == "charge.succeeded":
            conn.execute(
                "UPDATE memberships SET renews_on = renews_on + interval '1 month', status = 'active'"
                " WHERE id = (SELECT membership_id FROM payments"
                " WHERE paylane_charge_id = %s AND kind = 'renewal')",
                (data["id"],),
            )
        elif event["type"] == "charge.failed":
            conn.execute(
                "UPDATE memberships SET status = 'past_due'"
                " WHERE id = (SELECT membership_id FROM payments"
                " WHERE paylane_charge_id = %s AND kind = 'renewal') AND status = 'active'",
                (data["id"],),
            )
        else:
            log.info("Paylane event %s not used", event["type"])


@router.post("/paylane")
async def paylane_events(request: Request):
    payload = await request.body()
    if not paylane.signature_ok(payload, request.headers.get("Paylane-Signature", "")):
        raise HTTPException(400, "The signature does not match.")
    await run_in_threadpool(_handle, json.loads(payload))
    return {"ok": True}
