"""The two services Kilnhouse talks to: the text message gateway and Stripe."""

import os

import requests
import stripe

GATEWAY = "https://gateway.larkpost.example/v2/messages"


class TextNotSent(Exception):
    """The gateway did not take the message."""


def send_text(phone: str, text: str) -> str:
    """Hand one message to the gateway and return its id there."""
    try:
        answer = requests.post(
            GATEWAY,
            json={"to": phone, "from": "Kilnhouse", "text": text},
            headers={"Authorization": f"Bearer {os.environ.get('LARKPOST_KEY', '')}"},
            timeout=8,
        )
        answer.raise_for_status()
        return answer.json()["id"]
    except (requests.RequestException, KeyError) as problem:
        raise TextNotSent(type(problem).__name__) from problem


def refund_deposit(payment_intent: str, cents: int, booking_id: int) -> str:
    """Give back a part of a wheel deposit and return the id of the refund."""
    refund = stripe.Refund.create(
        payment_intent=payment_intent,
        amount=cents,
        api_key=os.environ["STRIPE_KEY"],
        idempotency_key=f"wheel-booking-{booking_id}-refund",
    )
    return refund.id
