"""The evenings on which the towers ring, read from a file."""

import tomllib
from dataclasses import dataclass
from datetime import UTC, date, datetime, time
from pathlib import Path
from zoneinfo import ZoneInfo

START = time(19, 30, tzinfo=ZoneInfo("Europe/London"))


@dataclass(frozen=True)
class Evening:
    date: date
    tower: str
    bells: int
    ringers: tuple[str, ...]

    @property
    def missing(self) -> int:
        """How many bells have nobody yet."""
        return max(self.bells - len(self.ringers), 0)

    @property
    def spare(self) -> int:
        """How many ringers come beyond the number of bells and take turns."""
        return max(len(self.ringers) - self.bells, 0)


def read(path: Path) -> list[Evening]:
    with path.open("rb") as file:
        entries = tomllib.load(file)["evening"]
    evenings = [
        Evening(entry["date"], entry["tower"], entry["bells"], tuple(entry["ringers"]))
        for entry in entries
    ]
    return sorted(evenings, key=lambda evening: (evening.date, evening.tower))


def from_day(evenings: list[Evening], day: date) -> list[Evening]:
    """The evenings that aren't over. An evening counts until its day ends."""
    return [evening for evening in evenings if evening.date >= day]


def of_ringer(evenings: list[Evening], name: str) -> list[Evening]:
    wanted = name.casefold()
    return [
        evening
        for evening in evenings
        if any(ringer.casefold() == wanted for ringer in evening.ringers)
    ]


def calendar(evenings: list[Evening]) -> str:
    """The evenings as a calendar that a phone can subscribe to (RFC 5545)."""
    lines = ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//Dovecote ringers//EN"]
    for evening in evenings:
        day = evening.date.strftime("%Y%m%d")
        start = datetime.combine(evening.date, START).astimezone(UTC)
        tower = evening.tower.replace(" ", "-").lower()
        lines += [
            "BEGIN:VEVENT",
            f"UID:{day}-{tower}@dovecote-ringers.example",
            f"DTSTAMP:{day}T000000Z",
            f"DTSTART:{start:%Y%m%dT%H%M%SZ}",
            "DURATION:PT1H30M",
            f"SUMMARY:Ringing at {evening.tower}",
            "END:VEVENT",
        ]
    lines.append("END:VCALENDAR")
    return "\r\n".join(lines) + "\r\n"
