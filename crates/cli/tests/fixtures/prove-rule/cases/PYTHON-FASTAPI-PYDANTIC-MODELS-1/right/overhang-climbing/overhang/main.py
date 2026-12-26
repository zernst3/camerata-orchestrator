"""Overhang Climbing: the routes on the wall, the members' own pages and the front desk."""

import hashlib
import logging
import os
from collections.abc import Iterator
from datetime import UTC, date, datetime
from typing import Annotated
from uuid import UUID, uuid4

from argon2 import PasswordHasher
from argon2.exceptions import VerificationError
from fastapi import Depends, FastAPI, Header, HTTPException, Query, status
from sqlalchemy import DateTime
from sqlmodel import Field, Session, SQLModel, create_engine, delete, select

logger = logging.getLogger("overhang")

engine = create_engine(os.environ["DATABASE_URL"], pool_pre_ping=True)
passwords = PasswordHasher()
app = FastAPI(title="Overhang Climbing")

MAX_PAGE = 50


class RouteBase(SQLModel):
    name: str = Field(min_length=1, max_length=80)
    grade: str = Field(schema_extra={"pattern": r"^[3-9][abc]?\+?$"})
    wall: str = Field(min_length=1, max_length=40)
    colour: str = Field(min_length=1, max_length=20)


class Route(RouteBase, table=True):
    __tablename__ = "routes"

    id: UUID = Field(default_factory=uuid4, primary_key=True)
    set_on: date = Field(default_factory=lambda: datetime.now(UTC).date())


class MemberCard(SQLModel):
    """What the desk needs to let somebody in."""

    id: UUID
    name: str
    email: str
    pass_until: date | None
    belay_checked: bool


class Member(SQLModel, table=True):
    __tablename__ = "members"

    id: UUID = Field(default_factory=uuid4, primary_key=True)
    name: str = Field(max_length=120, index=True)
    email: str = Field(max_length=254, unique=True)
    password_hash: str = Field(max_length=200)
    pass_until: date | None = None
    belay_checked: bool = False
    works_here: bool = False


class Login(SQLModel, table=True):
    """Written by the sign-in page, which the website and the desk share."""

    __tablename__ = "logins"

    token_hash: str = Field(max_length=64, primary_key=True)
    member_id: UUID = Field(foreign_key="members.id", index=True)
    expires_at: datetime = Field(sa_type=DateTime(timezone=True))


class NewPassword(SQLModel):
    current: str = Field(max_length=200)
    new: str = Field(min_length=12, max_length=200)


class BelayCheck(SQLModel):
    passed: bool


def get_session() -> Iterator[Session]:
    with Session(engine) as session:
        yield session


Db = Annotated[Session, Depends(get_session)]


def signed_in_member(session: Db, authorization: Annotated[str, Header()] = "") -> Member:
    scheme, _, token = authorization.partition(" ")
    member = session.exec(
        select(Member)
        .join(Login, Login.member_id == Member.id)
        .where(
            Login.token_hash == hashlib.sha256(token.encode()).hexdigest(),
            Login.expires_at > datetime.now(UTC),
        )
    ).first()
    if scheme.lower() != "bearer" or member is None:
        raise HTTPException(status.HTTP_401_UNAUTHORIZED, "Sign in first")
    return member


SignedIn = Annotated[Member, Depends(signed_in_member)]


def desk_staff(member: SignedIn) -> Member:
    if not member.works_here:
        raise HTTPException(status.HTTP_403_FORBIDDEN, "Only for the front desk")
    return member


Staff = Annotated[Member, Depends(desk_staff)]


def member_or_404(session: Session, member_id: UUID) -> Member:
    member = session.get(Member, member_id)
    if member is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such member")
    return member


@app.get("/health")
def health() -> dict[str, str]:
    return {"status": "ok"}


@app.get("/routes")
def list_routes(
    session: Db,
    wall: Annotated[str | None, Query(max_length=40)] = None,
    page: Annotated[int, Query(ge=1, le=100)] = 1,
) -> list[Route]:
    """The wall as every visitor sees it, newest routes first."""
    routes = select(Route).order_by(Route.set_on.desc(), Route.id)
    if wall is not None:
        routes = routes.where(Route.wall == wall)
    return list(session.exec(routes.limit(MAX_PAGE).offset((page - 1) * MAX_PAGE)))


@app.post("/routes", status_code=status.HTTP_201_CREATED)
def set_route(body: RouteBase, session: Db, staff: Staff) -> Route:
    route = Route(**body.model_dump())
    session.add(route)
    session.commit()
    session.refresh(route)
    logger.info("route %s set by %s", route.id, staff.id)
    return route


@app.get("/desk/members")
def find_members(
    session: Db, staff: Staff, name: Annotated[str, Query(min_length=2, max_length=60)]
) -> list[MemberCard]:
    found = session.exec(
        select(Member)
        .where(Member.name.icontains(name, autoescape=True))
        .order_by(Member.name, Member.id)
        .limit(MAX_PAGE)
    )
    return [MemberCard.model_validate(member) for member in found]


@app.get("/desk/members/{member_id}")
def open_member(member_id: UUID, session: Db, staff: Staff) -> MemberCard:
    """The desk's tablet opens this when a card is held against the reader."""
    member = member_or_404(session, member_id)
    logger.info("card of %s opened by %s", member.id, staff.id)
    return member


@app.put("/desk/members/{member_id}/belay-check", status_code=status.HTTP_204_NO_CONTENT)
def note_belay_check(member_id: UUID, body: BelayCheck, session: Db, staff: Staff) -> None:
    member = member_or_404(session, member_id)
    member.belay_checked = body.passed
    session.add(member)
    session.commit()
    logger.info("belay check of %s noted by %s", member.id, staff.id)


@app.get("/me/pass")
def my_pass(member: SignedIn):
    today = datetime.now(UTC).date()
    return {
        "name": member.name,
        "pass_until": member.pass_until,
        "may_climb": member.pass_until is not None and member.pass_until >= today,
        "may_belay": member.belay_checked,
    }


@app.put("/me/password", status_code=status.HTTP_204_NO_CONTENT)
def change_password(body: NewPassword, session: Db, member: SignedIn) -> None:
    try:
        passwords.verify(member.password_hash, body.current)
    except VerificationError as error:
        raise HTTPException(status.HTTP_403_FORBIDDEN, "That isn't your password") from error
    member.password_hash = passwords.hash(body.new)
    session.add(member)
    # Whoever else is signed in with the old password has to sign in again.
    session.exec(delete(Login).where(Login.member_id == member.id))
    session.commit()
