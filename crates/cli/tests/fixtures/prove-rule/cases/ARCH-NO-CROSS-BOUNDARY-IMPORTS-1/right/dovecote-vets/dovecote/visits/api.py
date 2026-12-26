"""What the rest of the practice may ask about visits."""

from dataclasses import dataclass
from datetime import date
from uuid import UUID

from psycopg import Connection

from . import records


class UnknownPet(Exception):
    """No pet has this id."""


class VisitClosed(Exception):
    """The visit is over, or there is none with this id."""


@dataclass(frozen=True)
class Billable:
    owner_id: UUID
    text: str
    cents: int


def start_visit(db: Connection, pet_id: UUID, vet_id: UUID, reason: str) -> UUID:
    row = records.add_visit(db, pet_id, vet_id, reason)
    if row is None:
        raise UnknownPet(pet_id)
    return row["id"]


def record_treatment(db: Connection, visit_id: UUID, name: str, cents: int) -> None:
    if not records.add_treatment(db, visit_id, name, cents):
        raise VisitClosed(visit_id)


def end_visit(db: Connection, visit_id: UUID) -> None:
    if not records.close_visit(db, visit_id):
        raise VisitClosed(visit_id)


def billable_between(db: Connection, first: date, end: date) -> list[Billable]:
    """The treatments of all visits that were closed from `first` on and before `end`."""
    return [
        Billable(row["owner_id"], f"{row['pet']}: {row['treatment']}", row["cents"])
        for row in records.treatments_between(db, first, end)
    ]
