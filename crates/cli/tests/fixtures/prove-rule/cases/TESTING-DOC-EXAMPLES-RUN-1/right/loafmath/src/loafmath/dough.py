"""The sums a baker does before the flour is on the scales."""

from collections.abc import Mapping
from types import MappingProxyType

STARTER_WATER = 0.5
"""A starter is half flour and half water."""


class Formula:
    """A dough in baker's percentages, with the flour as 100.

    >>> rye = Formula({"flour": 100, "water": 80, "salt": 2})
    >>> rye.total
    182
    """

    def __init__(self, shares: Mapping[str, float]) -> None:
        if shares.get("flour") != 100:
            raise ValueError("the flour of a formula is 100")
        if any(share <= 0 for share in shares.values()):
            raise ValueError("every share is more than 0")
        self.shares: Mapping[str, float] = MappingProxyType(dict(shares))

    @property
    def total(self) -> float:
        """All shares together."""
        return sum(self.shares.values())


def scale(formula: Formula, *, loaves: int, loaf_weight: float) -> dict[str, int]:
    """The grams of each ingredient for a number of loaves.

    ``loaf_weight`` is the weight of one piece of dough in grams, before it is baked.

    >>> rye = Formula({"flour": 100, "water": 80, "salt": 2})
    >>> scale(rye, loaves=2, loaf_weight=910)
    {'flour': 1000, 'water': 800, 'salt': 20}
    """
    if loaves < 1:
        raise ValueError("at least one loaf")
    if loaf_weight <= 0:
        raise ValueError("a loaf has a weight")
    per_share = loaves * loaf_weight / formula.total
    return {name: round(share * per_share) for name, share in formula.shares.items()}


def water_share(formula: Formula) -> float:
    """The water of a dough as a share of its flour, with both halves of the starter counted.

    >>> water_share(Formula({"flour": 100, "water": 65, "starter": 20}))
    68.2
    """
    starter = formula.shares.get("starter", 0)
    water = formula.shares.get("water", 0) + starter * STARTER_WATER
    flour = formula.shares["flour"] + starter * (1 - STARTER_WATER)
    return round(water / flour * 100, 1)


def loaves_from(flour: float, formula: Formula, *, loaf_weight: float) -> int:
    """How many whole loaves a bag of flour is enough for. ``flour`` is in grams.

    >>> rye = Formula({"flour": 100, "water": 80, "salt": 2})
    >>> loaves_from(5000, rye, loaf_weight=900)
    10
    """
    if flour < 0:
        raise ValueError("no less than no flour")
    if loaf_weight <= 0:
        raise ValueError("a loaf has a weight")
    return int(flour * formula.total / 100 // loaf_weight)
