"""What the shop's owner can change without a new release. The office tool writes the file."""

import json
from dataclasses import dataclass, fields
from pathlib import Path


@dataclass
class ShopConfig:
    free_postage_from_cents: int = 3500
    letter_cents: int = 240
    parcel_cents: int = 590
    letter_holds_packets: int = 12
    gift_from_packets: int = 20

    def load(self, path: Path) -> None:
        given = json.loads(path.read_text(encoding="utf-8"))
        known = {field.name for field in fields(self)}
        for name in given.keys() & known:
            setattr(self, name, int(given[name]))


config = ShopConfig()
