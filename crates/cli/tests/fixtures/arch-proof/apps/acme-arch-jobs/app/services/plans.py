"""The membership plans: a fixed list shipped with the code."""

import json
from functools import lru_cache
from pathlib import Path

_PLANS = Path(__file__).with_name("plans.json")


@lru_cache(maxsize=1)
def catalog() -> dict[str, dict]:
    return {plan["code"]: plan for plan in json.loads(_PLANS.read_text())}


def monthly_credits(code: str) -> int:
    return catalog()[code]["monthly_credits"]
