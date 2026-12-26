"""Exchange rates for the price labels of the tea shop.

The suppliers send their bills in rupees, yen and dollars. The labels are in euros.
"""

import json
import time
from collections.abc import Callable
from dataclasses import dataclass
from decimal import ROUND_HALF_UP, Decimal
from pathlib import Path

import requests

RATES_ADDRESS = "https://rates.fennelandfinch.example/latest"
CURRENCIES = ("INR", "JPY", "USD")

type Rates = dict[str, Decimal]


class RatesMissing(Exception):
    """There is no rate for a currency, or the rates could not be fetched."""


def fetch_rates(session: requests.Session) -> Rates:
    """The rates of today: how much of each currency one euro buys."""
    try:
        answer = session.get(
            RATES_ADDRESS, params={"symbols": ",".join(CURRENCIES)}, timeout=(3, 10)
        )
        answer.raise_for_status()
        found = answer.json(parse_float=Decimal, parse_int=Decimal)["rates"]
    except (requests.RequestException, KeyError) as error:
        raise RatesMissing("the rates could not be fetched") from error
    missing = [currency for currency in CURRENCIES if currency not in found]
    if missing:
        raise RatesMissing(f"no rate for {', '.join(missing)}")
    return {currency: found[currency] for currency in CURRENCIES}


def to_euros(amount: Decimal, currency: str, rates: Rates) -> Decimal:
    """An amount of a supplier's bill in euros and whole cents."""
    if currency not in rates:
        raise RatesMissing(f"no rate for {currency}")
    return (amount / rates[currency]).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)


def save_rates(path: Path, rates: Rates) -> None:
    """Keeps the rates for the label printer, which may read them at any moment."""
    draft = path.with_suffix(".new")
    draft.write_text(json.dumps({name: str(rate) for name, rate in rates.items()}))
    draft.replace(path)


def load_rates(path: Path) -> Rates:
    return {name: Decimal(rate) for name, rate in json.loads(path.read_text()).items()}


@dataclass
class RateKeeper:
    """Holds the rates for a while, so that a page of labels asks for them once."""

    fetch: Callable[[], Rates]
    seconds: float = 900
    clock: Callable[[], float] = time.monotonic
    _rates: Rates | None = None
    _fetched_at: float = 0

    def rates(self) -> Rates:
        now = self.clock()
        if self._rates is None or now - self._fetched_at >= self.seconds:
            self._rates = self.fetch()
            self._fetched_at = now
        return self._rates
