"""What the routes ask for: a database connection and the member signed in."""

from collections.abc import Iterator

import psycopg
from fastapi import Depends, HTTPException, Request
from psycopg.rows import dict_row

from app.auth import sessions
from app.config import settings


def get_conn() -> Iterator[psycopg.Connection]:
    conn = psycopg.connect(settings.database_url, autocommit=True, row_factory=dict_row)
    try:
        yield conn
    finally:
        conn.close()


def current_member(request: Request, conn=Depends(get_conn)) -> dict:
    token = request.cookies.get(sessions.SESSION_COOKIE)
    member_id = sessions.read(token) if token else None
    if member_id is None:
        raise HTTPException(401, "Please sign in.")
    member = conn.execute(
        "SELECT id, email, name, role, credits, paylane_customer FROM members"
        " WHERE id = %s AND archived_at IS NULL",
        (member_id,),
    ).fetchone()
    if member is None:
        raise HTTPException(401, "Please sign in.")
    return member


def require_admin(member=Depends(current_member)) -> dict:
    if member["role"] != "admin":
        raise HTTPException(403, "Only the studio team can do this.")
    return member


def require_staff(member=Depends(current_member)) -> dict:
    if member["role"] not in ("admin", "instructor"):
        raise HTTPException(403, "Only the studio team can do this.")
    return member
