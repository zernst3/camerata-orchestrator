"""Tilth & Row: the phone app of an allotment society. Every list in it scrolls on without end."""

import hashlib
import logging
import os
from collections.abc import Iterator
from datetime import UTC, date, datetime
from typing import Annotated

from fastapi import Depends, FastAPI, Header, HTTPException, Path, Query, Request, Response, status
from pydantic import BaseModel, ConfigDict, Field
from sqlalchemy import BigInteger, DateTime, ForeignKey, String, create_engine, func, or_, select
from sqlalchemy.orm import DeclarativeBase, Mapped, Session, mapped_column, sessionmaker

logger = logging.getLogger("tilth")

engine = create_engine(os.environ["DATABASE_URL"], pool_size=8, max_overflow=4, pool_pre_ping=True)
new_session = sessionmaker(engine, expire_on_commit=False)

#: What fits on two screens of a phone.
PAGE_SIZE = 25

app = FastAPI(title="Tilth & Row")


class Base(DeclarativeBase):
    pass


class Login(Base):
    __tablename__ = "logins"

    token_hash: Mapped[str] = mapped_column(String(64), primary_key=True)
    member_id: Mapped[int] = mapped_column(BigInteger)
    expires_at: Mapped[datetime] = mapped_column(DateTime(timezone=True))


class Notice(Base):
    __tablename__ = "notices"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True)
    member_id: Mapped[int] = mapped_column(BigInteger)
    text: Mapped[str] = mapped_column(String(1000))
    written_at: Mapped[datetime] = mapped_column(
        DateTime(timezone=True), default=lambda: datetime.now(UTC)
    )


class Comment(Base):
    __tablename__ = "comments"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True)
    notice_id: Mapped[int] = mapped_column(ForeignKey("notices.id"), index=True)
    member_id: Mapped[int] = mapped_column(BigInteger)
    text: Mapped[str] = mapped_column(String(500))


class Harvest(Base):
    __tablename__ = "harvests"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True)
    member_id: Mapped[int] = mapped_column(BigInteger, index=True)
    crop: Mapped[str] = mapped_column(String(60))
    grams: Mapped[int]
    picked_on: Mapped[date]


class Swap(Base):
    __tablename__ = "swaps"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True)
    member_id: Mapped[int] = mapped_column(BigInteger)
    offers: Mapped[str] = mapped_column(String(120))
    wants: Mapped[str] = mapped_column(String(120))
    closed: Mapped[bool] = mapped_column(default=False)


class Message(Base):
    __tablename__ = "messages"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True)
    sender_id: Mapped[int] = mapped_column(BigInteger, index=True)
    reader_id: Mapped[int] = mapped_column(BigInteger, index=True)
    text: Mapped[str] = mapped_column(String(1000))


class FromRow(BaseModel):
    model_config = ConfigDict(from_attributes=True)

    id: int


class NoticeOut(FromRow):
    member_id: int
    text: str
    written_at: datetime


class CommentOut(FromRow):
    member_id: int
    text: str


class HarvestOut(FromRow):
    crop: str
    grams: int
    picked_on: date


class SwapOut(FromRow):
    member_id: int
    offers: str
    wants: str


class MessageOut(FromRow):
    sender_id: int
    reader_id: int
    text: str


class Part[Row: FromRow](BaseModel):
    """One part of a list."""

    rows: list[Row]
    next: int | None


class HarvestIn(BaseModel):
    crop: str = Field(min_length=2, max_length=60)
    grams: int = Field(ge=1, le=500_000)
    picked_on: date


def database() -> Iterator[Session]:
    with new_session() as session:
        yield session


Database = Annotated[Session, Depends(database)]


def signed_in_member(db: Database, authorization: Annotated[str, Header()] = "") -> int:
    scheme, _, token = authorization.partition(" ")
    member_id = db.scalar(
        select(Login.member_id).where(
            Login.token_hash == hashlib.sha256(token.encode()).hexdigest(),
            Login.expires_at > func.now(),
        )
    )
    if scheme.lower() != "bearer" or member_id is None:
        raise HTTPException(status.HTTP_401_UNAUTHORIZED, "Sign in first")
    return member_id


Member = Annotated[int, Depends(signed_in_member)]
LARGEST = 2**63 - 1
RowId = Annotated[int, Path(ge=1, le=LARGEST)]
Before = Annotated[int, Query(ge=1, le=LARGEST)]


def next_of(rows: list) -> int | None:
    """Where the next part of a list starts, or nothing after the last part."""
    return rows[-1].id if len(rows) == PAGE_SIZE else None


@app.get("/healthz")
def health() -> dict[str, str]:
    return {"status": "ok"}


@app.get("/notices", response_model=Part[NoticeOut])
def notices(db: Database, member: Member, before: Before = LARGEST):
    """The notice board, newest first."""
    query = select(Notice).where(Notice.id < before).order_by(Notice.id.desc()).limit(PAGE_SIZE)
    rows = list(db.scalars(query))
    return {"rows": rows, "next": next_of(rows)}


@app.get("/notices/{notice_id}/comments", response_model=Part[CommentOut])
def comments(notice_id: RowId, db: Database, member: Member, before: Before = LARGEST):
    query = (
        select(Comment)
        .where(Comment.notice_id == notice_id, Comment.id < before)
        .order_by(Comment.id.desc())
        .limit(PAGE_SIZE)
    )
    rows = list(db.scalars(query))
    return {"rows": rows, "next": next_of(rows)}


@app.get("/swaps", response_model=list[SwapOut])
def swaps(
    request: Request,
    response: Response,
    db: Database,
    member: Member,
    starting_after: Before = LARGEST,
):
    """Seeds and plants that members swap. The society's website reads this list too."""
    query = (
        select(Swap)
        .where(Swap.closed.is_(False), Swap.id < starting_after)
        .order_by(Swap.id.desc())
        .limit(PAGE_SIZE)
    )
    rows = list(db.scalars(query))
    if following := next_of(rows):
        address = request.url.include_query_params(starting_after=following)
        response.headers["Link"] = f'<{address.path}?{address.query}>; rel="next"'
    return rows


@app.post("/harvests", status_code=status.HTTP_201_CREATED, response_model=HarvestOut)
def add_harvest(body: HarvestIn, db: Database, member: Member) -> Harvest:
    harvest = Harvest(member_id=member, **body.model_dump())
    db.add(harvest)
    db.commit()
    return harvest


@app.get("/harvests", response_model=Part[HarvestOut])
def harvests(db: Database, member: Member, page: Annotated[int, Query(ge=1, le=1000)] = 1):
    """The member's own harvest diary, newest entry first."""
    query = (
        select(Harvest)
        .where(Harvest.member_id == member)
        .order_by(Harvest.id.desc())
        .limit(PAGE_SIZE)
        .offset((page - 1) * PAGE_SIZE)
    )
    rows = list(db.scalars(query))
    return {"rows": rows, "next": page + 1 if len(rows) == PAGE_SIZE else None}


@app.delete("/harvests/{harvest_id}", status_code=status.HTTP_204_NO_CONTENT)
def remove_harvest(harvest_id: RowId, db: Database, member: Member) -> None:
    harvest = db.get(Harvest, harvest_id)
    if harvest is None or harvest.member_id != member:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such entry")
    db.delete(harvest)
    db.commit()
    logger.info("harvest %s removed", harvest_id)


@app.get("/messages", response_model=Part[MessageOut])
def messages(db: Database, member: Member, before: Before = LARGEST):
    """What the member has written and received, newest first."""
    query = (
        select(Message)
        .where(or_(Message.sender_id == member, Message.reader_id == member), Message.id < before)
        .order_by(Message.id.desc())
        .limit(PAGE_SIZE)
    )
    rows = list(db.scalars(query))
    return {"rows": rows, "next": next_of(rows)}
