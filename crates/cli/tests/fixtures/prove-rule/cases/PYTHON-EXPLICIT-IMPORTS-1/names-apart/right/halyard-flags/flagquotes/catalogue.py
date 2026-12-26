"""What a flag costs before tax and freight."""

from dataclasses import dataclass
from decimal import Decimal

__all__ = ["FINISHES", "MATERIALS", "Flag", "UnknownChoice", "flag_price", "flag_weight"]

VAT_RATE = Decimal("0.21")

# Euro and grams for each square metre.
MATERIALS = {
    "knitted polyester": (Decimal("18.40"), 115),
    "woven polyester": (Decimal("26.90"), 155),
    "sewn cotton": (Decimal("61.00"), 210),
}
FINISHES = {
    "rope and toggle": Decimal("4.20"),
    "brass eyelets": Decimal("3.10"),
    "sleeve": Decimal("5.75"),
}
SMALLEST_AREA = Decimal("0.25")


class UnknownChoice(ValueError):
    """The material or the finish isn't in the catalogue."""


@dataclass(frozen=True)
class Flag:
    width_cm: int
    height_cm: int
    material: str
    finish: str
    copies: int = 1

    def __post_init__(self) -> None:
        if self.material not in MATERIALS:
            raise UnknownChoice(f"No such material: {self.material}")
        if self.finish not in FINISHES:
            raise UnknownChoice(f"No such finish: {self.finish}")
        if min(self.width_cm, self.height_cm, self.copies) < 1:
            raise ValueError("A flag needs a size and at least one copy")

    @property
    def square_metres(self) -> Decimal:
        return Decimal(self.width_cm * self.height_cm) / 10_000


def flag_price(flag: Flag) -> Decimal:
    per_metre, _ = MATERIALS[flag.material]
    one = max(flag.square_metres, SMALLEST_AREA) * per_metre + FINISHES[flag.finish]
    return one * flag.copies


def flag_weight(flag: Flag) -> int:
    """In whole grams, with the cord and the hardware."""
    _, per_metre = MATERIALS[flag.material]
    return int(flag.square_metres * per_metre * flag.copies) + 60 * flag.copies
