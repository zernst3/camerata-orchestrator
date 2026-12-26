from dataclasses import dataclass
from datetime import datetime
from typing import Literal

Trend = Literal["rising", "falling", "steady"]

# Waves move a gauge by this much, so a smaller change says nothing.
WAVES_CENTIMETRES = 4


@dataclass(frozen=True)
class Level:
    measured_at: datetime
    centimetres: int


def trend(levels: list[Level]) -> Trend:
    """The direction of the water over a few readings, the newest one first."""
    if len(levels) < 2:
        return "steady"
    change = levels[0].centimetres - levels[-1].centimetres
    if abs(change) < WAVES_CENTIMETRES:
        return "steady"
    return "rising" if change > 0 else "falling"
