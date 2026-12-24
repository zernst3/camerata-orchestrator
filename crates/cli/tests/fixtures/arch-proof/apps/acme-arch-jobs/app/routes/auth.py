"""Sign up, sign in, sign out and password reset."""

import time

from fastapi import APIRouter, Depends, HTTPException, Request, Response
from pydantic import BaseModel, EmailStr, Field

from app.auth import captcha, passwords, sessions, tokens
from app.config import settings
from app.deps import get_conn
from app.services import mailer, outbox

router = APIRouter(prefix="/auth", tags=["auth"])

MAX_FAILURES = 5
WINDOW_SECONDS = 15 * 60
_failures: dict[str, list[float]] = {}


class SignUp(BaseModel):
    email: EmailStr
    name: str = Field(min_length=1, max_length=80)
    password: str = Field(min_length=10, max_length=200)
    captcha: str


class SignIn(BaseModel):
    email: EmailStr
    password: str
    captcha: str


class Forgot(BaseModel):
    email: EmailStr


class Reset(BaseModel):
    token: str
    password: str = Field(min_length=10, max_length=200)


def _client_ip(request: Request) -> str:
    return request.client.host if request.client else ""


def _start_session(response: Response, member_id: int) -> None:
    response.set_cookie(
        sessions.SESSION_COOKIE,
        sessions.issue(member_id),
        max_age=sessions.SESSION_DAYS * 86400,
        httponly=True,
        secure=True,
        samesite="lax",
    )


def _too_many(email: str) -> bool:
    now = time.time()
    recent = [t for t in _failures.get(email, []) if now - t < WINDOW_SECONDS]
    _failures[email] = recent
    return len(recent) >= MAX_FAILURES


@router.post("/sign-up", status_code=201)
def sign_up(body: SignUp, request: Request, response: Response, conn=Depends(get_conn)):
    if not captcha.passed(body.captcha, _client_ip(request)):
        raise HTTPException(400, "Please complete the check.")
    password_hash = passwords.hash_password(body.password)
    with conn.transaction():
        member = conn.execute(
            "INSERT INTO members (email, name, password_hash) VALUES (%s, %s, %s)"
            " ON CONFLICT (email) DO NOTHING RETURNING id",
            (body.email.lower(), body.name.strip(), password_hash),
        ).fetchone()
        if member is None:
            raise HTTPException(409, "There is already an account for this email. Try signing in.")
        outbox.email(
            conn,
            body.email,
            "Welcome to Acme Studio",
            f"Hi {body.name.strip()}, your account is ready. Book your first class at {settings.public_url}.",
        )
    _start_session(response, member["id"])
    return {"id": member["id"]}


@router.post("/sign-in")
def sign_in(body: SignIn, request: Request, response: Response, conn=Depends(get_conn)):
    email = body.email.lower()
    if _too_many(email):
        raise HTTPException(429, "Too many attempts. Try again in a few minutes.")
    if not captcha.passed(body.captcha, _client_ip(request)):
        raise HTTPException(400, "Please complete the check.")
    member = conn.execute(
        "SELECT id, password_hash FROM members WHERE email = %s AND archived_at IS NULL",
        (email,),
    ).fetchone()
    if member is None or not passwords.verify(body.password, member["password_hash"]):
        _failures.setdefault(email, []).append(time.time())
        raise HTTPException(401, "Email or password is wrong.")
    _failures.pop(email, None)
    _start_session(response, member["id"])
    return {"id": member["id"]}


@router.post("/sign-out", status_code=204)
def sign_out(response: Response):
    response.delete_cookie(sessions.SESSION_COOKIE)


@router.post("/forgot", status_code=202)
def forgot(body: Forgot, conn=Depends(get_conn)):
    member = conn.execute(
        "SELECT id, name FROM members WHERE email = %s AND archived_at IS NULL",
        (body.email.lower(),),
    ).fetchone()
    if member is not None:
        token = tokens.create_reset(conn, member["id"])
        link = f"{settings.public_url}/reset?token={token}"
        mailer.send_now(
            body.email,
            "Reset your Acme Studio password",
            f"Hi {member['name']}, choose a new password here within {tokens.RESET_MINUTES} minutes: {link}",
        )
    return {"ok": True}


@router.post("/reset")
def reset(body: Reset, conn=Depends(get_conn)):
    found = tokens.find_reset(conn, body.token)
    if found is None:
        raise HTTPException(400, "This link has expired. Ask for a new one.")
    conn.execute(
        "UPDATE members SET password_hash = %s, password_changed_at = now() WHERE id = %s",
        (passwords.hash_password(body.password), found["member_id"]),
    )
    tokens.mark_used(conn, found["id"])
    return {"ok": True}
