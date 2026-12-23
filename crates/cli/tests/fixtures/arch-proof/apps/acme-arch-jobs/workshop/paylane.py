from dataclasses import dataclass

import httpx

from .settings import settings

client = httpx.AsyncClient(
    base_url=str(settings.paylane_url),
    headers={"Authorization": f"Bearer {settings.paylane_key}"},
    timeout=10,
)


@dataclass
class Receipt:
    id: str
    settled: bool
    reference: str
    cents: int
    currency: str


async def open_page(reference: str, cents: int, currency: str, back_to: str) -> str:
    """Opens a payment page and hands back its address. Paylane adds `receipt` to `back_to`."""
    answer = await client.post(
        "/v1/pages",
        json={"reference": reference, "amount": cents, "currency": currency, "return_url": back_to},
    )
    answer.raise_for_status()
    return answer.json()["url"]


async def read_receipt(number: str) -> Receipt | None:
    answer = await client.get("/v1/receipts", params={"id": number})
    answer.raise_for_status()
    found = answer.json()["receipts"]
    if not found:
        return None
    first = found[0]
    return Receipt(
        id=first["id"],
        settled=first["status"] == "settled",
        reference=first["reference"],
        cents=first["amount"],
        currency=first["currency"],
    )


async def collect(reference: str, person_id: int, cents: int, currency: str) -> str:
    """Takes a bill from the account that a customer has given to Paylane.

    Paylane settles a reference only once. For a bill that was paid before, on a page or in an
    earlier round, it takes nothing and answers with the first payment.
    """
    answer = await client.post(
        "/v1/debits",
        json={"reference": reference, "customer": f"person-{person_id}", "amount": cents, "currency": currency},
        headers={"Idempotency-Key": f"bill-{reference}"},
    )
    answer.raise_for_status()
    return answer.json()["id"]
