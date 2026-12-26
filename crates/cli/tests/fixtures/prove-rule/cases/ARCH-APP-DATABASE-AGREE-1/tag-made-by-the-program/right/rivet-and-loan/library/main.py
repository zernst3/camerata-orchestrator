"""The desk of the tool library: take in tools, lend them and take them back."""

import os
from datetime import date, datetime, timedelta
from hmac import compare_digest
from uuid import UUID
from zoneinfo import ZoneInfo

from flask import Flask, abort, jsonify, request
from pydantic import BaseModel, EmailStr, Field, ValidationError
from sqlalchemy import create_engine, select
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import joinedload, sessionmaker

from .models import Loan, Member, Tool

LOAN_DAYS = 14
LIBRARY_ZONE = ZoneInfo("Europe/London")
DESK_TOKEN = os.environ["DESK_TOKEN"].encode()

engine = create_engine(os.environ["DATABASE_URL"], pool_pre_ping=True)
new_session = sessionmaker(engine, expire_on_commit=False)

app = Flask(__name__)
app.config["MAX_CONTENT_LENGTH"] = 64 * 1024


class NewMember(BaseModel):
    name: str = Field(min_length=1, max_length=120)
    phone: str = Field(pattern=r"^\+[0-9]{8,15}$")
    email: EmailStr | None = None


class NewTool(BaseModel):
    asset_tag: str = Field(pattern=r"^[A-Z]{2}-[0-9]{4}$")
    name: str = Field(min_length=1, max_length=120)
    shelf: str = Field(min_length=1, max_length=12)


class NewLoan(BaseModel):
    asset_tag: str = Field(max_length=40)
    member_id: UUID


@app.before_request
def desk_only():
    token = request.headers.get("Authorization", "").removeprefix("Bearer ")
    if not compare_digest(token.encode(), DESK_TOKEN):
        abort(401)


@app.errorhandler(ValidationError)
def form_is_wrong(error: ValidationError):
    fields = [".".join(str(part) for part in e["loc"]) for e in error.errors()]
    return jsonify(problem="form", fields=fields), 400


@app.errorhandler(IntegrityError)
def exists_already(error: IntegrityError):
    """The database refused a row: a second member, tool or loan of the same kind."""
    return jsonify(problem="exists-already"), 409


def today() -> date:
    return datetime.now(LIBRARY_ZONE).date()


def as_json(tool: Tool) -> dict[str, str]:
    return {"id": str(tool.id), "asset_tag": tool.asset_tag, "name": tool.name, "shelf": tool.shelf}


@app.post("/members")
def add_member():
    form = NewMember.model_validate(request.get_json())
    with new_session.begin() as session:
        email = form.email.lower() if form.email else None
        member = Member(name=form.name, phone=form.phone, email=email)
        session.add(member)
    return jsonify(id=str(member.id)), 201


@app.post("/tools")
def take_in_tool():
    form = NewTool.model_validate(request.get_json())
    with new_session.begin() as session:
        tool = Tool(
            asset_tag=form.asset_tag,
            name=form.name,
            shelf=form.shelf,
        )
        session.add(tool)
    return jsonify(as_json(tool)), 201


@app.get("/tools")
def find_tools():
    name = request.args.get("name", "").strip()[:120]
    with new_session() as session:
        tools = session.scalars(
            select(Tool)
            .where(Tool.retired.is_(False), Tool.name.icontains(name, autoescape=True))
            .order_by(Tool.name)
            .limit(50)
        ).all()
    return jsonify(tools=[as_json(tool) for tool in tools])


@app.post("/loans")
def lend():
    form = NewLoan.model_validate(request.get_json())
    with new_session.begin() as session:
        tool = session.scalars(
            select(Tool).where(Tool.asset_tag == form.asset_tag, Tool.retired.is_(False))
        ).one_or_none()
        if tool is None or session.get(Member, form.member_id) is None:
            abort(404)
        loan = Loan(
            tool_id=tool.id,
            member_id=form.member_id,
            lent_on=today(),
            due_on=today() + timedelta(days=LOAN_DAYS),
        )
        session.add(loan)
    return jsonify(id=str(loan.id), due_on=loan.due_on.isoformat()), 201


@app.post("/loans/<uuid:loan_id>/return")
def take_back(loan_id: UUID):
    with new_session.begin() as session:
        loan = session.get(Loan, loan_id, with_for_update=True)
        if loan is None or loan.returned_on is not None:
            abort(404)
        loan.returned_on = today()
    return "", 204


@app.get("/loans/late")
def late_loans():
    with new_session() as session:
        loans = session.scalars(
            select(Loan)
            .options(joinedload(Loan.tool), joinedload(Loan.member))
            .where(Loan.returned_on.is_(None), Loan.due_on < today())
            .order_by(Loan.due_on)
            .limit(200)
        ).all()
    return jsonify(
        loans=[
            {
                "tool": loan.tool.name,
                "member": loan.member.name,
                "phone": loan.member.phone,
                "due_on": loan.due_on.isoformat(),
            }
            for loan in loans
        ]
    )
