"""What a visiting boat pays for its berth. The harbour office and the pay machine both ask here."""

from dataclasses import dataclass
from datetime import date, timedelta
from decimal import ROUND_CEILING, Decimal
from enum import Enum

PER_METRE = Decimal("2.60")
HIGH_SEASON_PER_METRE = Decimal("3.40")
SHORTEST_BILLED = 6
POWER_PER_NIGHT = Decimal("4.50")
# A catamaran lies across one berth and half of the next.
CATAMARAN_SHARE = Decimal("1.5")
WEEK_DISCOUNT = Decimal("0.10")
FREE_HOURS = 4


class Hull(Enum):
    SINGLE = "single"
    CATAMARAN = "catamaran"


class BoatTooLong(ValueError):
    """Boats of this length lie at the commercial quay."""


@dataclass(frozen=True)
class Stay:
    arrives: date
    nights: int
    metres: Decimal
    hull: Hull = Hull.SINGLE
    power: bool = False

    def __post_init__(self) -> None:
        if self.nights < 0:
            raise ValueError("A stay can't end before it begins")
        if self.metres > 24:
            raise BoatTooLong(f"{self.metres} m is too long for the visitors' pier")


def is_high_season(day: date) -> bool:
    return day.month in (6, 7, 8)


def billed_metres(metres: Decimal) -> int:
    """Every metre that has begun counts, and small boats pay for six."""
    return max(int(metres.to_integral_value(rounding=ROUND_CEILING)), SHORTEST_BILLED)


def night_fee(stay: Stay, night: date) -> Decimal:
    rate = HIGH_SEASON_PER_METRE if is_high_season(night) else PER_METRE
    fee = billed_metres(stay.metres) * rate
    if stay.hull is Hull.CATAMARAN:
        fee *= CATAMARAN_SHARE
    return fee + (POWER_PER_NIGHT if stay.power else 0)


def berth_fee(stay: Stay) -> Decimal:
    nights = [stay.arrives + timedelta(days=n) for n in range(stay.nights)]
    fee = sum((night_fee(stay, night) for night in nights), Decimal(0))
    if stay.nights >= 7:
        fee -= fee * WEEK_DISCOUNT
    return fee.quantize(Decimal("0.01"))


def day_visit_fee(metres: Decimal, hours: int, day: date) -> Decimal:
    """A boat that leaves again the same day pays half a night after the free hours."""
    if hours <= FREE_HOURS:
        return Decimal("0.00")
    one_night = night_fee(Stay(arrives=day, nights=1, metres=metres), day)
    return (one_night / 2).quantize(Decimal("0.01"))
