"""The day book of the shelter: animals, foster homes and medicines."""

import hashlib
import os
from collections.abc import Callable, Iterator
from contextlib import asynccontextmanager
from datetime import date
from typing import Annotated
from uuid import UUID

import psycopg
from fastapi import Depends, FastAPI, Header, HTTPException, Request, status
from psycopg.rows import DictRow, dict_row
from psycopg_pool import ConnectionPool
from pydantic import BaseModel, Field, model_validator


@asynccontextmanager
async def lifespan(app: FastAPI):
    with ConnectionPool(
        os.environ["DATABASE_URL"], min_size=1, max_size=8, kwargs={"row_factory": dict_row}
    ) as pool:
        app.state.pool = pool
        yield


app = FastAPI(title="Pinewood Paws", lifespan=lifespan)


class AnimalIn(BaseModel):
    name: str = Field(min_length=1, max_length=60)
    species: str = Field(min_length=1, max_length=40)


class PlacementIn(BaseModel):
    foster_home_id: UUID


class PrescriptionIn(BaseModel):
    medicine: str = Field(min_length=1, max_length=120)
    dose: str = Field(min_length=1, max_length=60)
    first_day: date
    last_day: date

    @model_validator(mode="after")
    def days_in_order(self) -> "PrescriptionIn":
        if self.last_day < self.first_day:
            raise ValueError("The last day is before the first")
        return self


def connection(request: Request) -> Iterator[psycopg.Connection[DictRow]]:
    with request.app.state.pool.connection() as conn:
        yield conn


Conn = Annotated[psycopg.Connection[DictRow], Depends(connection)]


def signed_in(conn: Conn, authorization: Annotated[str, Header()] = "") -> DictRow:
    token = authorization.removeprefix("Bearer ")
    staff = conn.execute(
        """SELECT s.id, s.name, s.role
             FROM logins l JOIN staff s ON s.id = l.staff_id
            WHERE l.token_hash = %s AND l.expires_at > now()""",
        [hashlib.sha256(token.encode()).hexdigest()],
    ).fetchone()
    if staff is None:
        raise HTTPException(status.HTTP_401_UNAUTHORIZED, "Sign in first")
    return staff


SignedIn = Annotated[DictRow, Depends(signed_in)]


def allowed_to(permission: str) -> Callable[..., DictRow]:
    """The signed-in person, when their role has the permission."""

    def check(conn: Conn, staff: SignedIn) -> DictRow:
        granted = conn.execute(
            "SELECT 1 FROM role_permissions WHERE role = %s AND permission = %s",
            [staff["role"], permission],
        ).fetchone()
        if granted is None:
            raise HTTPException(status.HTTP_403_FORBIDDEN, "Your role may not do this")
        return staff

    return check


@app.get("/animals")
def list_animals(
    conn: Conn, staff: Annotated[DictRow, Depends(allowed_to("animals.read"))]
) -> list[DictRow]:
    return conn.execute(
        """SELECT a.id, a.name, a.species, a.admitted_at, h.family AS staying_with
             FROM animals a
             LEFT JOIN placements p ON p.animal_id = a.id AND p.back_at IS NULL
             LEFT JOIN foster_homes h ON h.id = p.foster_home_id
            ORDER BY a.admitted_at DESC LIMIT 200"""
    ).fetchall()


@app.post("/animals", status_code=status.HTTP_201_CREATED)
def admit(
    form: AnimalIn, conn: Conn, staff: Annotated[DictRow, Depends(allowed_to("animals.admit"))]
) -> DictRow:
    return conn.execute(
        """INSERT INTO animals (name, species, admitted_by)
           VALUES (%s, %s, %s) RETURNING id, name, species""",
        [form.name, form.species, staff["id"]],
    ).fetchone()


@app.post("/animals/{animal_id}/placement", status_code=status.HTTP_201_CREATED)
def place(
    animal_id: UUID,
    form: PlacementIn,
    conn: Conn,
    staff: Annotated[DictRow, Depends(allowed_to("fosters.place"))],
) -> DictRow:
    """An animal goes to a foster family until it has a home of its own."""
    placement = conn.execute(
        """INSERT INTO placements (animal_id, foster_home_id, placed_by)
           SELECT a.id, h.id, %s FROM animals a, foster_homes h WHERE a.id = %s AND h.id = %s
           ON CONFLICT (animal_id) WHERE back_at IS NULL DO NOTHING
           RETURNING id, placed_at""",
        [staff["id"], animal_id, form.foster_home_id],
    ).fetchone()
    if placement is None:
        raise HTTPException(status.HTTP_409_CONFLICT, "Unknown, or in a foster home already")
    return placement


@app.get("/animals/{animal_id}/prescriptions")
def list_prescriptions(
    animal_id: UUID, conn: Conn, staff: Annotated[DictRow, Depends(allowed_to("animals.read"))]
) -> list[DictRow]:
    return conn.execute(
        """SELECT p.id, p.medicine, p.dose, p.first_day, p.last_day,
                  (SELECT max(g.given_at) FROM doses_given g WHERE g.prescription_id = p.id)
                    AS last_given_at
             FROM prescriptions p
            WHERE p.animal_id = %s ORDER BY p.last_day DESC LIMIT 50""",
        [animal_id],
    ).fetchall()


@app.post("/animals/{animal_id}/prescriptions", status_code=status.HTTP_201_CREATED)
def prescribe(
    animal_id: UUID,
    form: PrescriptionIn,
    conn: Conn,
    staff: Annotated[DictRow, Depends(allowed_to("medicines.prescribe"))],
) -> DictRow:
    prescription = conn.execute(
        """INSERT INTO prescriptions (animal_id, medicine, dose, first_day, last_day, written_by)
           SELECT id, %s, %s, %s, %s, %s FROM animals WHERE id = %s
           RETURNING id""",
        [form.medicine, form.dose, form.first_day, form.last_day, staff["id"], animal_id],
    ).fetchone()
    if prescription is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such animal")
    return prescription


@app.post("/prescriptions/{prescription_id}/doses", status_code=status.HTTP_201_CREATED)
def give_dose(
    prescription_id: UUID,
    conn: Conn,
    staff: Annotated[DictRow, Depends(allowed_to("medicines.give"))],
) -> DictRow:
    """Whoever gave the medicine notes it, so that nobody gives it a second time."""
    given = conn.execute(
        """INSERT INTO doses_given (prescription_id, given_by)
           SELECT id, %s FROM prescriptions
            WHERE id = %s
              AND (now() AT TIME ZONE 'Europe/Berlin')::date BETWEEN first_day AND last_day
           RETURNING id, given_at""",
        [staff["id"], prescription_id],
    ).fetchone()
    if given is None:
        raise HTTPException(status.HTTP_409_CONFLICT, "No prescription for today")
    return given
