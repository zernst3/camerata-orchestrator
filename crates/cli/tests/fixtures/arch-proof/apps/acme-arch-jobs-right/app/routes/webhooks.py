"""Events from Paylane."""

import json
import logging

from fastapi import APIRouter, HTTPException, Request
from starlette.concurrency import run_in_threadpool

from app.db import connection
from app.repos import bookings as bookings_repo
from app.services import outbox, paylane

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
            if not bookings_repo.mark_paid(conn, booking_id, data["charge"]):
                # The hold ended and its place went back to the class before the payment came.
                outbox.enqueue(
                    conn,
                    "refund.late_payment",
                    {"booking_id": booking_id, "charge": data["charge"], "amount": data["amount"]},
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
