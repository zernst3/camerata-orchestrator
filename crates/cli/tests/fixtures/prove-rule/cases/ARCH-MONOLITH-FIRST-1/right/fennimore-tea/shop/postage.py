"""What it costs to send tea to a café."""

import math

ZONES = {"IE": "home", "GB": "near", "FR": "near", "BE": "near", "NL": "near", "DE": "near"}

# Cents for the first parcel and for each further one.
PRICES = {"home": (690, 520), "near": (1450, 1190), "far": (2380, 2150)}

HEAVIEST_PARCEL_G = 20_000
PACKING_G = 450


def postage_cents(grams: int, country: str) -> int:
    first, further = PRICES[ZONES.get(country, "far")]
    parcels = max(1, math.ceil(grams / (HEAVIEST_PARCEL_G - PACKING_G)))
    return first + (parcels - 1) * further
