"""The rows behind the visits."""

from datetime import date
from typing import Any
from uuid import UUID

from psycopg import Connection


def add_visit(db: Connection, pet_id: UUID, vet_id: UUID, reason: str) -> dict[str, Any] | None:
    return db.execute(
        """
        INSERT INTO visits (pet_id, vet_id, reason)
        SELECT id, %s, %s FROM pets WHERE id = %s
        RETURNING id, started_at
        """,
        [vet_id, reason, pet_id],
    ).fetchone()


def add_treatment(db: Connection, visit_id: UUID, name: str, cents: int) -> bool:
    added = db.execute(
        """
        INSERT INTO treatments (visit_id, name, cents)
        SELECT id, %s, %s FROM visits WHERE id = %s AND closed_at IS NULL
        """,
        [name, cents, visit_id],
    )
    return added.rowcount == 1


def close_visit(db: Connection, visit_id: UUID) -> bool:
    closed = db.execute(
        "UPDATE visits SET closed_at = now() WHERE id = %s AND closed_at IS NULL", [visit_id]
    )
    return closed.rowcount == 1


def treatments_between(db: Connection, first: date, end: date) -> list[dict[str, Any]]:
    return db.execute(
        """
        SELECT pets.owner_id, pets.name AS pet, treatments.name AS treatment, treatments.cents
        FROM treatments
        JOIN visits ON visits.id = treatments.visit_id
        JOIN pets ON pets.id = visits.pet_id
        WHERE visits.closed_at >= %s AND visits.closed_at < %s
        ORDER BY pets.owner_id, visits.closed_at, treatments.name
        """,
        [first, end],
    ).fetchall()


def day_sheet(db: Connection, day: date) -> list[dict[str, Any]]:
    return db.execute(
        """
        SELECT visits.id, visits.started_at, visits.closed_at, visits.reason,
               pets.name AS pet, pets.species
        FROM visits JOIN pets ON pets.id = visits.pet_id
        WHERE visits.started_at >= %s AND visits.started_at < %s::date + 1
        ORDER BY visits.started_at LIMIT 200
        """,
        [day, day],
    ).fetchall()
