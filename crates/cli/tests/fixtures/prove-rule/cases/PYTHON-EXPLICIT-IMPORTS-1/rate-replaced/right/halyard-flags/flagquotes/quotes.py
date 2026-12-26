"""Puts the price of the flags, the freight and the tax together into one quote."""

from collections.abc import Sequence
from dataclasses import dataclass
from datetime import date, timedelta
from decimal import ROUND_HALF_UP, Decimal

from .catalogue import VAT_RATE, Flag, flag_price, flag_weight
from .freight import Parcel, delivery_days, freight_price, freight_vat

__all__ = ["Quote", "quote_for", "quote_text"]

CENT = Decimal("0.01")
VALID_FOR = timedelta(days=30)
WORKSHOP_DAYS = 6

# From this many copies on, this share of the goods is taken off.
DISCOUNTS = [(100, Decimal("0.15")), (25, Decimal("0.08")), (10, Decimal("0.04"))]


@dataclass(frozen=True)
class Quote:
    goods: Decimal
    discount: Decimal
    freight: Decimal
    vat: Decimal
    valid_until: date
    days_until_delivery: int

    @property
    def total(self) -> Decimal:
        return self.goods - self.discount + self.freight + self.vat


def in_cents(amount: Decimal) -> Decimal:
    return amount.quantize(CENT, rounding=ROUND_HALF_UP)


def discount_for(flags: Sequence[Flag], goods: Decimal) -> Decimal:
    copies = sum(flag.copies for flag in flags)
    for least, share in DISCOUNTS:
        if copies >= least:
            return goods * share
    return Decimal(0)


def quote_for(flags: Sequence[Flag], to_island: bool, today: date) -> Quote:
    if not flags:
        raise ValueError("A quote needs at least one flag")
    goods = sum((flag_price(flag) for flag in flags), Decimal(0))
    discount = discount_for(flags, goods)
    parcel = Parcel(grams=sum(flag_weight(flag) for flag in flags), to_island=to_island)
    goods_vat = (goods - discount) * VAT_RATE
    return Quote(
        goods=in_cents(goods),
        discount=in_cents(discount),
        freight=in_cents(freight_price(parcel)),
        vat=in_cents(goods_vat + freight_vat(parcel)),
        valid_until=today + VALID_FOR,
        days_until_delivery=WORKSHOP_DAYS + delivery_days(parcel),
    )


def quote_text(quote: Quote) -> str:
    lines = [("Flags", quote.goods)]
    if quote.discount:
        lines.append(("Discount", -quote.discount))
    lines += [("Freight", quote.freight), ("VAT", quote.vat), ("Total", quote.total)]
    table = "\n".join(f"{name:<10}{amount:>10.2f} EUR" for name, amount in lines)
    return (
        f"{table}\n\nWith you in about {quote.days_until_delivery} working days."
        f"\nThis quote holds until {quote.valid_until:%d.%m.%Y}."
    )
