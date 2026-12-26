"""The basket of the seed shop: what is in it, what it costs and how it travels."""

from collections.abc import Iterable
from dataclasses import dataclass, field

from .config import config

# Days from the order until the packets are in the letter box.
DELIVERY_DAYS = {"DE": 2, "AT": 4, "NL": 3}


class NotShippedThere(ValueError):
    """Seeds may not be sent to this country."""


@dataclass(frozen=True)
class Seeds:
    name: str
    price_cents: int


@dataclass(frozen=True)
class Line:
    seeds: Seeds
    packets: int


@dataclass
class Basket:
    lines: list[Line] = field(default_factory=list)

    def add(self, seeds: Seeds, packets: int = 1) -> None:
        if packets < 1:
            raise ValueError("Add at least one packet")
        for place, line in enumerate(self.lines):
            if line.seeds == seeds:
                self.lines[place] = Line(seeds, line.packets + packets)
                return
        self.lines.append(Line(seeds, packets))

    @property
    def packets(self) -> int:
        return sum(line.packets for line in self.lines)

    @property
    def goods_cents(self) -> int:
        return sum(line.seeds.price_cents * line.packets for line in self.lines)

    @property
    def postage_cents(self) -> int:
        if not self.lines or self.goods_cents >= config.free_postage_from_cents:
            return 0
        if self.packets <= config.letter_holds_packets:
            return config.letter_cents
        return config.parcel_cents

    @property
    def total_cents(self) -> int:
        return self.goods_cents + self.postage_cents

    @property
    def has_gift(self) -> bool:
        return self.packets >= config.gift_from_packets


def delivery_days(country: str) -> int:
    try:
        return DELIVERY_DAYS[country]
    except KeyError:
        raise NotShippedThere(country) from None


def packing_list(lines: Iterable[Line]) -> str:
    return "\n".join(f"{line.packets:>3} x {line.seeds.name}" for line in lines)
