"""Spindle Tool Library: members borrow drills and ladders and bring them back."""

import hashlib
import logging
import os
from collections.abc import Iterator
from datetime import UTC, date, datetime, timedelta
from typing import Annotated
from uuid import UUID, uuid4

import httpx
from fastapi import BackgroundTasks, Depends, FastAPI, Header, HTTPException, Query, status
from pydantic import BaseModel, ConfigDict, Field
from sqlalchemy import Date, DateTime, ForeignKey, String, create_engine, select, update
from sqlalchemy.orm import (
    DeclarativeBase,
    Mapped,
    Session,
    joinedload,
    mapped_column,
    relationship,
    sessionmaker,
)

logger = logging.getLogger("toolshed")

MAIL_URL = os.environ["MAIL_URL"]
MAIL_KEY = os.environ["MAIL_KEY"]
MAX_PAGE = 50

engine = create_engine(os.environ["DATABASE_URL"], pool_size=8, max_overflow=4, pool_pre_ping=True)
SessionLocal = sessionmaker(engine, expire_on_commit=False)

app = FastAPI(title="Spindle Tool Library")


class Base(DeclarativeBase):
    pass


class Member(Base):
    __tablename__ = "members"

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid4)
    name: Mapped[str] = mapped_column(String(120))
    email: Mapped[str] = mapped_column(String(254), unique=True)


class Login(Base):
    """Written by the website, where the members sign in."""

    __tablename__ = "logins"

    token_hash: Mapped[str] = mapped_column(String(64), primary_key=True)
    member_id: Mapped[UUID] = mapped_column(ForeignKey("members.id"))
    expires_at: Mapped[datetime] = mapped_column(DateTime(timezone=True))


class Tool(Base):
    __tablename__ = "tools"

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid4)
    name: Mapped[str] = mapped_column(String(120), index=True)
    shelf: Mapped[str] = mapped_column(String(8))
    is_out: Mapped[bool] = mapped_column(default=False)


class Loan(Base):
    __tablename__ = "loans"

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid4)
    member_id: Mapped[UUID] = mapped_column(ForeignKey("members.id"), index=True)
    tool_id: Mapped[UUID] = mapped_column(ForeignKey("tools.id"), index=True)
    due_on: Mapped[date] = mapped_column(Date)
    returned_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True))

    member: Mapped[Member] = relationship()
    tool: Mapped[Tool] = relationship()


class ToolOut(BaseModel):
    model_config = ConfigDict(from_attributes=True)

    id: UUID
    name: str
    shelf: str
    is_out: bool


class LoanIn(BaseModel):
    tool_id: UUID
    days: int = Field(default=7, ge=1, le=21)


class LoanOut(BaseModel):
    model_config = ConfigDict(from_attributes=True)

    id: UUID
    tool_id: UUID
    due_on: date
    returned_at: datetime | None


def get_session() -> Iterator[Session]:
    with SessionLocal() as session:
        yield session


Db = Annotated[Session, Depends(get_session)]


def signed_in_member(session: Db, authorization: Annotated[str, Header()] = "") -> Member:
    scheme, _, token = authorization.partition(" ")
    member = session.scalar(
        select(Member)
        .join(Login, Login.member_id == Member.id)
        .where(
            Login.token_hash == hashlib.sha256(token.encode()).hexdigest(),
            Login.expires_at > datetime.now(UTC),
        )
    )
    if scheme.lower() != "bearer" or member is None:
        raise HTTPException(status.HTTP_401_UNAUTHORIZED, "Sign in first")
    return member


SignedIn = Annotated[Member, Depends(signed_in_member)]


@app.get("/health")
def health() -> dict[str, str]:
    return {"status": "ok"}


@app.get("/tools")
def list_tools(
    session: Db,
    name: Annotated[str, Query(max_length=60)] = "",
    page: Annotated[int, Query(ge=1, le=200)] = 1,
) -> list[ToolOut]:
    tools = session.scalars(
        select(Tool)
        .where(Tool.name.icontains(name, autoescape=True))
        .order_by(Tool.name, Tool.id)
        .limit(MAX_PAGE)
        .offset((page - 1) * MAX_PAGE)
    )
    return [ToolOut.model_validate(tool) for tool in tools]


@app.get("/loans")
def my_loans(session: Db, member: SignedIn) -> list[LoanOut]:
    loans = session.scalars(
        select(Loan).where(Loan.member_id == member.id).order_by(Loan.due_on.desc()).limit(MAX_PAGE)
    )
    return [LoanOut.model_validate(loan) for loan in loans]


def mail_receipt(loan_id: UUID) -> None:
    """Runs after the answer has gone out."""
    with SessionLocal() as session:
        loan = session.get_one(
            Loan, loan_id, options=[joinedload(Loan.member), joinedload(Loan.tool)]
        )
        message = {
            "to": loan.member.email,
            "subject": f"You have borrowed: {loan.tool.name}",
            "text": f"Please bring it back to shelf {loan.tool.shelf} by {loan.due_on:%d %B}.",
        }
    try:
        answer = httpx.post(
            f"{MAIL_URL}/messages",
            json=message,
            headers={"Authorization": f"Bearer {MAIL_KEY}"},
            timeout=10,
        )
        answer.raise_for_status()
    except httpx.HTTPError as error:
        logger.error("receipt for loan %s not sent: %s", loan_id, type(error).__name__)


@app.post("/loans", status_code=status.HTTP_201_CREATED)
def borrow(body: LoanIn, session: Db, member: SignedIn, later: BackgroundTasks) -> LoanOut:
    taken = session.execute(
        update(Tool).where(Tool.id == body.tool_id, Tool.is_out.is_(False)).values(is_out=True)
    )
    if taken.rowcount == 0:
        raise HTTPException(status.HTTP_409_CONFLICT, "This tool is out or not ours")
    loan = Loan(
        member_id=member.id,
        tool_id=body.tool_id,
        due_on=datetime.now(UTC).date() + timedelta(days=body.days),
    )
    session.add(loan)
    session.commit()
    later.add_task(mail_receipt, loan.id)
    return LoanOut.model_validate(loan)


@app.post("/loans/{loan_id}/return")
def bring_back(loan_id: UUID, session: Db, member: SignedIn) -> LoanOut:
    loan = session.scalar(
        select(Loan).where(Loan.id == loan_id, Loan.member_id == member.id).with_for_update()
    )
    if loan is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such loan")
    if loan.returned_at is None:
        loan.returned_at = datetime.now(UTC)
        session.execute(update(Tool).where(Tool.id == loan.tool_id).values(is_out=False))
        session.commit()
    return LoanOut.model_validate(loan)
