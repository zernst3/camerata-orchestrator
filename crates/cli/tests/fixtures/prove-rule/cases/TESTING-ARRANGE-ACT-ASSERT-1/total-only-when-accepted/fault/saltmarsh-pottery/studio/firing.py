"""What the studio charges for a firing, and the small rules of its counter."""

from dataclasses import dataclass, field
from datetime import date

GRAMS_PER_STEP = 250
CENTS_PER_STEP = {"bisque": 120, "glaze": 180, "raku": 300}
STAMPS_PER_CARD = 10
MONDAY = 0


@dataclass(frozen=True)
class Voucher:
    code: str
    percent: int
    last_day: date


@dataclass(frozen=True)
class Piece:
    grams: int
    firing: str


@dataclass(frozen=True)
class Quote:
    """An answer for the counter. A refused quote has a reason and costs nothing."""

    accepted: bool
    total_cents: int = 0
    reason: str = ""


class CardEmpty(Exception):
    """The gift card doesn't hold enough for this payment."""


@dataclass
class GiftCard:
    cents: int
    payments: list[int] = field(default_factory=list)

    def pay(self, cents: int) -> None:
        if cents <= 0:
            raise ValueError("a payment has to be more than nothing")
        if cents > self.cents:
            raise CardEmpty(f"{self.cents} cents left, {cents} needed")
        self.cents -= cents
        self.payments.append(cents)


def price_of(piece: Piece) -> int:
    """The price of one piece in cents. Every started step of 250 grams counts."""
    if piece.grams <= 0:
        raise ValueError("a piece has a weight")
    steps = -(-piece.grams // GRAMS_PER_STEP)
    return steps * CENTS_PER_STEP[piece.firing]


def quote_firing(pieces: list[Piece], voucher: Voucher | None, today: date) -> Quote:
    """What a shelf of pieces costs, with the voucher taken off."""
    if not pieces:
        return Quote(accepted=False, reason="nothing to fire")
    total = sum(price_of(piece) for piece in pieces)
    if voucher is None:
        return Quote(accepted=True, total_cents=total)
    if today > voucher.last_day:
        return Quote(accepted=False, reason="the voucher has run out")
    return Quote(accepted=True, total_cents=total - total * voucher.percent // 100)


def receipt_number(year: int, running: int) -> str:
    return f"{year}-{running:04d}"


def is_open_on(day: date) -> bool:
    return day.weekday() != MONDAY


def free_firings(stamps: int) -> int:
    """How many firings a customer has for free: one for each full card."""
    return stamps // STAMPS_PER_CARD
