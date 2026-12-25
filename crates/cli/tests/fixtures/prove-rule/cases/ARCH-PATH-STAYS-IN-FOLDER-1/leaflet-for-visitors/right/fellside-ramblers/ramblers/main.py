"""Fellside Ramblers: the programme of walks, the leaflets for them and members' photos."""

import hashlib
import logging
import os
from collections.abc import Iterator
from datetime import UTC, date, datetime
from pathlib import Path
from typing import Annotated
from uuid import UUID, uuid4

from fastapi import Depends, FastAPI, Header, HTTPException, Query, UploadFile, status
from fastapi.responses import FileResponse
from pydantic import BaseModel, ConfigDict, Field
from sqlalchemy import DateTime, ForeignKey, String, create_engine, func, select
from sqlalchemy.orm import DeclarativeBase, Mapped, Session, mapped_column, sessionmaker

logger = logging.getLogger("ramblers")

engine = create_engine(os.environ["DATABASE_URL"], pool_pre_ping=True)
new_session = sessionmaker(engine, expire_on_commit=False)

LEAFLETS = Path(os.environ["LEAFLET_FOLDER"]).resolve()
PHOTOS = Path(os.environ["PHOTO_FOLDER"]).resolve()
PHOTO_BYTES = 6 * 1024 * 1024
JPEG_START = b"\xff\xd8\xff"

app = FastAPI(title="Fellside Ramblers")


class Base(DeclarativeBase):
    pass


class Member(Base):
    __tablename__ = "members"

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid4)
    name: Mapped[str] = mapped_column(String(80))
    leads_walks: Mapped[bool] = mapped_column(default=False)


class Login(Base):
    __tablename__ = "logins"

    token_hash: Mapped[str] = mapped_column(String(64), primary_key=True)
    member_id: Mapped[UUID] = mapped_column(ForeignKey("members.id"))
    expires_at: Mapped[datetime] = mapped_column(DateTime(timezone=True))


class Walk(Base):
    __tablename__ = "walks"

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid4)
    leader_id: Mapped[UUID] = mapped_column(ForeignKey("members.id"))
    title: Mapped[str] = mapped_column(String(120))
    day: Mapped[date] = mapped_column(index=True)
    miles: Mapped[int]
    leaflet: Mapped[str | None] = mapped_column(String(120))


class Photo(Base):
    __tablename__ = "photos"

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid4)
    walk_id: Mapped[UUID] = mapped_column(ForeignKey("walks.id"), index=True)
    member_id: Mapped[UUID] = mapped_column(ForeignKey("members.id"))


class NewWalk(BaseModel):
    title: str = Field(min_length=3, max_length=120)
    day: date
    miles: int = Field(ge=1, le=40)


class WalkOut(BaseModel):
    model_config = ConfigDict(from_attributes=True)

    id: UUID
    title: str
    day: date
    miles: int
    leaflet: str | None


class PhotoOut(BaseModel):
    model_config = ConfigDict(from_attributes=True)

    id: UUID


def database() -> Iterator[Session]:
    with new_session() as session:
        yield session


Database = Annotated[Session, Depends(database)]


def current_member(db: Database, authorization: Annotated[str, Header()] = "") -> Member:
    scheme, _, token = authorization.partition(" ")
    member = None
    if scheme.lower() == "bearer" and token:
        member = db.scalar(
            select(Member)
            .join(Login, Login.member_id == Member.id)
            .where(
                Login.token_hash == hashlib.sha256(token.encode()).hexdigest(),
                Login.expires_at > datetime.now(UTC),
            )
        )
    if member is None:
        raise HTTPException(status.HTTP_401_UNAUTHORIZED, "Sign in first")
    return member


Caller = Annotated[Member, Depends(current_member)]


@app.get("/walks", response_model=list[WalkOut])
def programme(db: Database, page: Annotated[int, Query(ge=1, le=200)] = 1) -> list[Walk]:
    """The coming walks. Each one names its leaflet, such as `2026/autumn/striding-edge.pdf`."""
    found = db.scalars(
        select(Walk)
        .where(Walk.day >= date.today())
        .order_by(Walk.day, Walk.id)
        .limit(30)
        .offset((page - 1) * 30)
    )
    return list(found)


@app.post("/walks", status_code=status.HTTP_201_CREATED, response_model=WalkOut)
def add_walk(body: NewWalk, member: Caller, db: Database) -> Walk:
    if not member.leads_walks:
        raise HTTPException(status.HTTP_403_FORBIDDEN, "Only walk leaders can add walks")
    if body.day <= date.today():
        raise HTTPException(status.HTTP_422_UNPROCESSABLE_CONTENT, "Choose a later day")
    walk = Walk(leader_id=member.id, title=body.title, day=body.day, miles=body.miles)
    db.add(walk)
    db.commit()
    return walk


@app.get("/leaflets")
def leaflet(
    name: Annotated[str, Query(min_length=1, max_length=120, pattern=r"^[^\x00]+$")],
) -> FileResponse:
    """The printed leaflet of a walk, with its map and the meeting point."""
    file = (LEAFLETS / name).resolve()
    if not file.is_relative_to(LEAFLETS) or not file.is_file():
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such leaflet")
    return FileResponse(file, filename=file.name)


@app.get("/walks/{walk_id}/photos", response_model=list[PhotoOut])
def photos_of_walk(walk_id: UUID, member: Caller, db: Database) -> list[Photo]:
    found = db.scalars(select(Photo).where(Photo.walk_id == walk_id).order_by(Photo.id).limit(100))
    return list(found)


@app.post(
    "/walks/{walk_id}/photos", status_code=status.HTTP_201_CREATED, response_model=PhotoOut
)
def add_photo(walk_id: UUID, upload: UploadFile, member: Caller, db: Database) -> Photo:
    walk = db.get(Walk, walk_id)
    if walk is None or walk.day > date.today():
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such walk yet")
    mine = db.scalar(
        select(func.count())
        .select_from(Photo)
        .where(Photo.walk_id == walk_id, Photo.member_id == member.id)
    )
    if mine and mine >= 20:
        raise HTTPException(status.HTTP_409_CONFLICT, "Twenty photos of a walk are enough")
    content = upload.file.read(PHOTO_BYTES + 1)
    if len(content) > PHOTO_BYTES or not content.startswith(JPEG_START):
        raise HTTPException(status.HTTP_422_UNPROCESSABLE_CONTENT, "Send a JPEG of up to 6 MB")
    photo = Photo(id=uuid4(), walk_id=walk_id, member_id=member.id)
    file = PHOTOS / f"{photo.id}.jpg"
    file.write_bytes(content)
    db.add(photo)
    try:
        db.commit()
    except Exception:
        file.unlink(missing_ok=True)
        raise
    logger.info("photo %s (%d bytes) added to walk %s", photo.id, len(content), walk_id)
    return photo


@app.get("/photos/{photo_id}")
def photo_file(photo_id: UUID, member: Caller) -> FileResponse:
    file = PHOTOS / f"{photo_id}.jpg"
    if not file.is_file():
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such photo")
    return FileResponse(file, media_type="image/jpeg")
