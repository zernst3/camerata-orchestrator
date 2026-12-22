from dataclasses import dataclass
from datetime import datetime


@dataclass(frozen=True)
class Payment:
    amount_cents: int
    paid_at: datetime


def pay(amount_cents: int) -> Payment:
    return Payment(amount_cents=amount_cents, paid_at=datetime.now())
