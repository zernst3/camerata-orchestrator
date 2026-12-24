"""The Paylane payment API: charges, checkouts, refunds and transfers to instructors."""

import hashlib
import hmac
import time

from app.config import settings
from app.services.http import session

ATTEMPTS = 3


class PaylaneError(Exception):
    def __init__(self, status: int, body: dict):
        super().__init__(body.get("message", f"Paylane answered {status}"))
        self.status = status
        self.body = body

    @property
    def declined(self) -> bool:
        return self.status == 402


def _post(path: str, payload: dict, key: str | None = None) -> dict:
    headers = {"Authorization": f"Bearer {settings.paylane_key}"}
    if key:
        headers["Idempotency-Key"] = key
    for attempt in range(1, ATTEMPTS + 1):
        res = session.post(f"{settings.paylane_url}{path}", json=payload, headers=headers)
        # Only a request with a key is sent again: Paylane answers a repeat with the first result.
        if res.status_code < 500 or key is None or attempt == ATTEMPTS:
            break
        time.sleep(0.5 * 2**attempt)
    body = res.json() if res.content else {}
    if res.status_code >= 400:
        raise PaylaneError(res.status_code, body)
    return body


def charge(customer: str, amount_cents: int, description: str, key: str | None = None) -> dict:
    return _post(
        "/charges",
        {
            "customer": customer,
            "amount": amount_cents,
            "currency": "eur",
            "description": description,
        },
        key,
    )


def create_checkout(amount_cents: int, description: str, metadata: dict, key: str) -> dict:
    return _post(
        "/checkouts",
        {
            "amount": amount_cents,
            "currency": "eur",
            "description": description,
            "metadata": metadata,
            "success_url": f"{settings.public_url}/bookings?paid=1",
            "cancel_url": f"{settings.public_url}/bookings",
        },
        key,
    )


def refund(charge_id: str, amount_cents: int, key: str) -> dict:
    return _post("/refunds", {"charge": charge_id, "amount": amount_cents}, key)


def transfer(account: str, amount_cents: int, description: str, key: str | None = None) -> dict:
    return _post(
        "/transfers",
        {"destination": account, "amount": amount_cents, "currency": "eur", "description": description},
        key,
    )


def signature_ok(payload: bytes, header: str) -> bool:
    try:
        stamp, sent = (part.split("=", 1)[1] for part in header.split(","))
    except ValueError:
        return False
    if abs(time.time() - int(stamp)) > 300:
        return False
    expected = hmac.new(
        settings.paylane_webhook_secret.encode(), f"{stamp}.".encode() + payload, hashlib.sha256
    ).hexdigest()
    return hmac.compare_digest(expected, sent)
