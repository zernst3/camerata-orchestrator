"""Berth desk of the North Quay marina: skippers announce a visit and see what awaits them."""

import asyncio
import hashlib
import logging
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager
from datetime import date, datetime, timedelta
from typing import Annotated, Any
from uuid import UUID, uuid4

import httpx
from fastapi import Depends, FastAPI, Header, HTTPException, Request, status
from pydantic import BaseModel, Field
from pydantic_settings import BaseSettings
from sqlalchemy import Date, DateTime, ForeignKey, Integer, String, func, select
from sqlalchemy.ext.asyncio import AsyncSession, async_sessionmaker, create_async_engine
from sqlalchemy.orm import DeclarativeBase, Mapped, mapped_column

logger = logging.getLogger("marina")


class Settings(BaseSettings):
    database_url: str
    forecast_url: str
    tides_url: str
    lock_url: str
    harbour_code: str = "NQM"


settings = Settings()  # type: ignore[call-arg]
engine = create_async_engine(
    settings.database_url, pool_size=8, connect_args={"command_timeout": 5}
)
new_session = async_sessionmaker(engine, expire_on_commit=False)


class Base(DeclarativeBase):
    pass


class SkipperSession(Base):
    __tablename__ = "skipper_sessions"
    token_hash: Mapped[str] = mapped_column(String(64), primary_key=True)
    skipper_id: Mapped[UUID]
    expires_at: Mapped[datetime] = mapped_column(DateTime(timezone=True))


class Berth(Base):
    __tablename__ = "berths"
    id: Mapped[int] = mapped_column(primary_key=True)
    pier: Mapped[str] = mapped_column(String(4))
    length_cm: Mapped[int] = mapped_column(Integer)
    depth_cm: Mapped[int] = mapped_column(Integer)


class Visit(Base):
    __tablename__ = "visits"
    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid4)
    skipper_id: Mapped[UUID] = mapped_column(index=True)
    berth_id: Mapped[int] = mapped_column(ForeignKey("berths.id"), index=True)
    boat: Mapped[str] = mapped_column(String(80))
    arrives_on: Mapped[date] = mapped_column(Date)
    leaves_on: Mapped[date] = mapped_column(Date)


@asynccontextmanager
async def lifespan(app: FastAPI) -> AsyncIterator[None]:
    async with httpx.AsyncClient(timeout=6) as client:
        app.state.client = client
        yield
    await engine.dispose()


app = FastAPI(title="North Quay Marina", lifespan=lifespan)


async def database() -> AsyncIterator[AsyncSession]:
    async with new_session() as session:
        yield session


def outside(request: Request) -> httpx.AsyncClient:
    return request.app.state.client


Database = Annotated[AsyncSession, Depends(database)]
Outside = Annotated[httpx.AsyncClient, Depends(outside)]


async def signed_in_skipper(db: Database, authorization: Annotated[str, Header()] = "") -> UUID:
    scheme, _, token = authorization.partition(" ")
    if scheme.lower() == "bearer" and token:
        skipper = await db.scalar(
            select(SkipperSession.skipper_id).where(
                SkipperSession.token_hash == hashlib.sha256(token.encode()).hexdigest(),
                SkipperSession.expires_at > func.now(),
            )
        )
        if skipper is not None:
            return skipper
    raise HTTPException(status.HTTP_401_UNAUTHORIZED, "Sign in first")


Skipper = Annotated[UUID, Depends(signed_in_skipper)]


class VisitOut(BaseModel):
    id: UUID
    boat: str
    berth_id: int
    arrives_on: date
    leaves_on: date


class Arrival(BaseModel):
    visit: VisitOut
    wind_knots: float
    high_water: list[str]
    lock_opens: list[str]


class BerthDay(BaseModel):
    pier: str
    length_cm: int = Field(description="Longest boat that fits")
    depth_cm: int
    taken: bool


def as_out(visit: Visit) -> VisitOut:
    return VisitOut(
        id=visit.id,
        boat=visit.boat,
        berth_id=visit.berth_id,
        arrives_on=visit.arrives_on,
        leaves_on=visit.leaves_on,
    )


async def ask(client: httpx.AsyncClient, url: str, day: date) -> dict[str, Any]:
    """The answer of one of the harbour services for a day."""
    try:
        answer = await client.get(
            url, params={"harbour": settings.harbour_code, "day": day.isoformat()}
        )
        answer.raise_for_status()
        return answer.json()
    except httpx.HTTPError as error:
        logger.error("no answer from %s: %s", url, type(error).__name__)
        raise HTTPException(
            status.HTTP_502_BAD_GATEWAY, "The harbour services don't answer right now"
        ) from error


@app.get("/healthz")
async def healthz() -> dict[str, str]:
    return {"status": "ok"}


@app.get("/visits")
async def my_visits(skipper: Skipper, db: Database) -> list[VisitOut]:
    found = await db.scalars(
        select(Visit)
        .where(Visit.skipper_id == skipper, Visit.leaves_on >= func.current_date())
        .order_by(Visit.arrives_on)
        .limit(50)
    )
    return [as_out(visit) for visit in found]


@app.get("/visits/{visit_id}/arrival")
async def arrival(visit_id: UUID, skipper: Skipper, db: Database, client: Outside) -> Arrival:
    """What a skipper needs to plan the way in: wind, high water and the times of the lock."""
    visit = await db.scalar(
        select(Visit).where(Visit.id == visit_id, Visit.skipper_id == skipper)
    )
    if visit is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such visit")

    day = visit.arrives_on
    forecast, tides, lock = await asyncio.gather(
        ask(client, f"{settings.forecast_url}/daily", day),
        ask(client, f"{settings.tides_url}/high-water", day),
        ask(client, f"{settings.lock_url}/openings", day),
    )
    return Arrival(
        visit=as_out(visit),
        wind_knots=forecast["wind_knots"],
        high_water=tides["times"],
        lock_opens=lock["times"],
    )


@app.delete("/visits/{visit_id}", status_code=status.HTTP_204_NO_CONTENT)
async def cancel_visit(visit_id: UUID, skipper: Skipper, db: Database) -> None:
    visit = await db.scalar(
        select(Visit).where(Visit.id == visit_id, Visit.skipper_id == skipper)
    )
    if visit is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such visit")
    if visit.arrives_on <= date.today():
        raise HTTPException(status.HTTP_409_CONFLICT, "This visit has begun")
    await db.delete(visit)
    await db.commit()


@app.get("/berths/{berth_id}/days/{day}")
async def berth_on_a_day(berth_id: int, day: date, skipper: Skipper, db: Database) -> BerthDay:
    if not date.today() <= day <= date.today() + timedelta(days=365):
        raise HTTPException(status.HTTP_422_UNPROCESSABLE_CONTENT, "Pick a day in the next year")
    berth = await db.scalar(select(Berth).where(Berth.id == berth_id))
    visits = await db.scalar(
        select(func.count())
        .select_from(Visit)
        .where(Visit.berth_id == berth_id, Visit.arrives_on <= day, Visit.leaves_on > day)
    )
    if berth is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such berth")
    return BerthDay(
        pier=berth.pier,
        length_cm=berth.length_cm,
        depth_cm=berth.depth_cm,
        taken=bool(visits),
    )
