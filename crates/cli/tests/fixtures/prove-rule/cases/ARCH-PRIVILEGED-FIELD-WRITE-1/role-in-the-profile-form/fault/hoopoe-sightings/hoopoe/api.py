"""Hoopoe: birdwatchers note what they saw, and admins check the rare ones."""

import hashlib
import logging
import os
import secrets
from collections.abc import AsyncIterator
from datetime import UTC, date, datetime, timedelta
from typing import Annotated, Literal
from uuid import UUID, uuid4

from argon2 import PasswordHasher
from argon2.exceptions import VerifyMismatchError
from fastapi import Depends, FastAPI, Header, HTTPException, Query, Request, status
from fastapi.concurrency import run_in_threadpool
from pydantic import BaseModel, ConfigDict, EmailStr, Field, field_validator
from slowapi import Limiter, _rate_limit_exceeded_handler
from slowapi.errors import RateLimitExceeded
from slowapi.util import get_remote_address
from sqlalchemy import DateTime, ForeignKey, String, func, select
from sqlalchemy.exc import IntegrityError
from sqlalchemy.ext.asyncio import AsyncSession, async_sessionmaker, create_async_engine
from sqlalchemy.orm import DeclarativeBase, Mapped, mapped_column

logger = logging.getLogger("hoopoe")

engine = create_async_engine(os.environ["DATABASE_URL"], pool_size=10, pool_pre_ping=True)
new_session = async_sessionmaker(engine, expire_on_commit=False)
hasher = PasswordHasher()

SESSION_DAYS = 30
PAGE_SIZE = 50

limiter = Limiter(key_func=get_remote_address)

app = FastAPI(title="Hoopoe")
app.state.limiter = limiter
app.add_exception_handler(RateLimitExceeded, _rate_limit_exceeded_handler)


class Base(DeclarativeBase):
    pass


class Account(Base):
    __tablename__ = "accounts"

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid4)
    email: Mapped[str] = mapped_column(String(254), unique=True)
    password_hash: Mapped[str] = mapped_column(String(200))
    display_name: Mapped[str] = mapped_column(String(60))
    home_region: Mapped[str] = mapped_column(String(60), default="")
    newsletter: Mapped[bool] = mapped_column(default=False)
    role: Mapped[str] = mapped_column(String(10), default="watcher")
    plan: Mapped[str] = mapped_column(String(10), default="free")


class Login(Base):
    __tablename__ = "logins"

    token_hash: Mapped[str] = mapped_column(String(64), primary_key=True)
    account_id: Mapped[UUID] = mapped_column(ForeignKey("accounts.id", ondelete="CASCADE"))
    expires_at: Mapped[datetime] = mapped_column(DateTime(timezone=True))


class Sighting(Base):
    __tablename__ = "sightings"

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid4)
    account_id: Mapped[UUID] = mapped_column(ForeignKey("accounts.id"), index=True)
    species: Mapped[str] = mapped_column(String(80))
    place: Mapped[str] = mapped_column(String(120))
    seen_on: Mapped[date] = mapped_column(index=True)
    confirmed: Mapped[bool] = mapped_column(default=False)


class SignUp(BaseModel):
    email: EmailStr
    password: str = Field(min_length=10, max_length=128)
    display_name: str = Field(min_length=1, max_length=60)


class SignIn(BaseModel):
    email: EmailStr
    password: str = Field(max_length=128)


class Token(BaseModel):
    token: str


class ProfileChange(BaseModel):
    display_name: str = Field(default="", min_length=1, max_length=60)
    home_region: str = Field(default="", max_length=60)
    newsletter: bool = False
    role: Literal["watcher", "admin"] = "watcher"


class Profile(BaseModel):
    model_config = ConfigDict(from_attributes=True)

    id: UUID
    display_name: str
    home_region: str
    newsletter: bool
    role: str
    plan: str


class Rights(BaseModel):
    role: Literal["watcher", "admin"]
    plan: Literal["free", "patron"]


class SightingIn(BaseModel):
    species: str = Field(min_length=2, max_length=80)
    place: str = Field(min_length=2, max_length=120)
    seen_on: date

    @field_validator("seen_on")
    @classmethod
    def not_in_the_future(cls, day: date) -> date:
        if day > date.today():
            raise ValueError("Choose today or an earlier day")
        return day


class SightingOut(BaseModel):
    model_config = ConfigDict(from_attributes=True)

    id: UUID
    species: str
    place: str
    seen_on: date
    confirmed: bool


async def database() -> AsyncIterator[AsyncSession]:
    async with new_session() as session:
        yield session


Database = Annotated[AsyncSession, Depends(database)]


def token_hash(token: str) -> str:
    return hashlib.sha256(token.encode()).hexdigest()


def password_fits(account: Account, password: str) -> bool:
    try:
        return hasher.verify(account.password_hash, password)
    except VerifyMismatchError:
        return False


async def current_account(db: Database, authorization: Annotated[str, Header()] = "") -> Account:
    scheme, _, token = authorization.partition(" ")
    account = None
    if scheme.lower() == "bearer" and token:
        account = await db.scalar(
            select(Account)
            .join(Login, Login.account_id == Account.id)
            .where(Login.token_hash == token_hash(token), Login.expires_at > func.now())
        )
    if account is None:
        raise HTTPException(status.HTTP_401_UNAUTHORIZED, "Sign in first")
    return account


Caller = Annotated[Account, Depends(current_account)]


async def current_admin(account: Caller) -> Account:
    if account.role != "admin":
        raise HTTPException(status.HTTP_403_FORBIDDEN, "Only admins can do this")
    return account


Admin = Annotated[Account, Depends(current_admin)]


@app.post("/accounts", status_code=status.HTTP_201_CREATED, response_model=Profile)
@limiter.limit("5/minute")
async def sign_up(request: Request, body: SignUp, db: Database) -> Account:
    account = Account(
        email=body.email.lower(),
        password_hash=await run_in_threadpool(hasher.hash, body.password),
        display_name=body.display_name,
    )
    db.add(account)
    try:
        await db.commit()
    except IntegrityError:
        raise HTTPException(status.HTTP_409_CONFLICT, "This address has an account") from None
    return account


@app.post("/logins", status_code=status.HTTP_201_CREATED, response_model=Token)
@limiter.limit("10/minute")
async def sign_in(request: Request, body: SignIn, db: Database) -> Token:
    account = await db.scalar(select(Account).where(Account.email == body.email.lower()))
    if account is None or not await run_in_threadpool(password_fits, account, body.password):
        raise HTTPException(status.HTTP_401_UNAUTHORIZED, "Wrong address or password")
    token = secrets.token_urlsafe(32)
    expires_at = datetime.now(UTC) + timedelta(days=SESSION_DAYS)
    db.add(Login(token_hash=token_hash(token), account_id=account.id, expires_at=expires_at))
    await db.commit()
    return Token(token=token)


@app.get("/me", response_model=Profile)
async def my_profile(account: Caller) -> Account:
    return account


@app.patch("/me", response_model=Profile)
async def change_profile(body: ProfileChange, account: Caller, db: Database) -> Account:
    for name, value in body.model_dump(exclude_unset=True).items():
        setattr(account, name, value)
    await db.commit()
    return account


@app.post("/sightings", status_code=status.HTTP_201_CREATED, response_model=SightingOut)
async def add_sighting(body: SightingIn, account: Caller, db: Database) -> Sighting:
    sighting = Sighting(account_id=account.id, **body.model_dump())
    db.add(sighting)
    await db.commit()
    return sighting


@app.get("/sightings", response_model=list[SightingOut])
async def my_sightings(
    account: Caller, db: Database, page: Annotated[int, Query(ge=1, le=1000)] = 1
) -> list[Sighting]:
    found = await db.scalars(
        select(Sighting)
        .where(Sighting.account_id == account.id)
        .order_by(Sighting.seen_on.desc(), Sighting.id)
        .limit(PAGE_SIZE)
        .offset((page - 1) * PAGE_SIZE)
    )
    return list(found)


@app.get("/sightings/species")
async def my_species(account: Caller, db: Database) -> dict[str, int]:
    """The life list: every species with its count. It comes with the patron plan."""
    if account.plan != "patron":
        raise HTTPException(status.HTTP_402_PAYMENT_REQUIRED, "The life list is for patrons")
    found = await db.execute(
        select(Sighting.species, func.count())
        .where(Sighting.account_id == account.id)
        .group_by(Sighting.species)
        .order_by(Sighting.species)
    )
    return {species: count for species, count in found}


@app.post("/sightings/{sighting_id}/confirmation", response_model=SightingOut)
async def confirm_sighting(sighting_id: UUID, admin: Admin, db: Database) -> Sighting:
    sighting = await db.get(Sighting, sighting_id)
    if sighting is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such sighting")
    sighting.confirmed = True
    await db.commit()
    logger.info("sighting %s confirmed by %s", sighting.id, admin.id)
    return sighting


@app.put("/accounts/{account_id}/rights", response_model=Profile)
async def set_rights(account_id: UUID, body: Rights, admin: Admin, db: Database) -> Account:
    account = await db.get(Account, account_id)
    if account is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such account")
    account.role = body.role
    account.plan = body.plan
    await db.commit()
    logger.info("rights of %s set by %s", account.id, admin.id)
    return account
