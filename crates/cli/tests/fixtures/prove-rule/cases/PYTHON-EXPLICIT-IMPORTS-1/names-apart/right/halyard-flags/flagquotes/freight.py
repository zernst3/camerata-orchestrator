"""What it costs to send a parcel, from the carrier's price list of this year."""

from dataclasses import dataclass
from decimal import Decimal

# Letters and parcels to islands go by the post, which is taxed at the lower rate.
POST_VAT_RATE = Decimal("0.09")
CARRIER_VAT_RATE = Decimal("0.21")

HEAVIEST_GRAMS = 30_000
PACKAGING_GRAMS = 180

# Up to this weight in grams, for this price in euro.
MAINLAND = [(2_000, Decimal("5.95")), (10_000, Decimal("8.50")), (30_000, Decimal("14.20"))]
ISLANDS = [(2_000, Decimal("9.80")), (10_000, Decimal("16.40")), (30_000, Decimal("31.00"))]


class TooHeavy(ValueError):
    """The carrier takes no parcel of this weight."""


@dataclass(frozen=True)
class Parcel:
    grams: int
    to_island: bool

    @property
    def total_grams(self) -> int:
        return self.grams + PACKAGING_GRAMS


def freight_price(parcel: Parcel) -> Decimal:
    for limit, price in ISLANDS if parcel.to_island else MAINLAND:
        if parcel.total_grams <= limit:
            return price
    raise TooHeavy(f"{parcel.total_grams} g is more than {HEAVIEST_GRAMS} g")


def freight_vat(parcel: Parcel) -> Decimal:
    rate = POST_VAT_RATE if parcel.to_island else CARRIER_VAT_RATE
    return freight_price(parcel) * rate


def delivery_days(parcel: Parcel) -> int:
    return 5 if parcel.to_island else 2
