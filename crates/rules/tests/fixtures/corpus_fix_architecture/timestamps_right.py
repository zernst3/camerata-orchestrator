from dataclasses import dataclass
from datetime import datetime, timezone
from zoneinfo import ZoneInfo


@dataclass(frozen=True)
class Appointment:
    booked_at: datetime
    # Agreed with the patient in local time, so the zone's name is kept with it.
    starts_at_local: datetime
    zone: ZoneInfo


def from_row(row: dict) -> Appointment:
    return Appointment(
        booked_at=row["booked_at"].astimezone(timezone.utc),
        starts_at_local=row["starts_at_local"],
        zone=ZoneInfo(row["zone"]),
    )
