"""The studio team's pages: members, classes, packs, money and the numbers of the week."""

import csv
import io
import logging
from collections import defaultdict
from datetime import UTC, date, datetime

import httpx
from fastapi import APIRouter, Depends, HTTPException, Query, Response
from pydantic import BaseModel, Field
from starlette.concurrency import run_in_threadpool

from app.config import settings
from app.db import connection, replica
from app.deps import current_member, get_conn, require_admin
from app.services import calendar

log = logging.getLogger(__name__)

router = APIRouter(prefix="/admin", tags=["admin"])

PAGE_SIZE = 20


# ── Members ────────────────────────────────────────────────────────────────────────────────


class Note(BaseModel):
    text: str = Field(min_length=1, max_length=2000)


class CreditChange(BaseModel):
    change: int = Field(ge=-50, le=50)
    reason: str = Field(min_length=3, max_length=200)


@router.get("/members")
def members(
    q: str | None = None,
    page: int = Query(1, ge=1),
    admin=Depends(require_admin),
    conn=Depends(get_conn),
):
    pattern = f"%{q.strip()}%" if q else "%"
    return conn.execute(
        "SELECT id, email, name, role, credits, created_at FROM members"
        " WHERE archived_at IS NULL AND (email ILIKE %s OR name ILIKE %s)"
        " ORDER BY created_at DESC LIMIT %s OFFSET %s",
        (pattern, pattern, PAGE_SIZE, (page - 1) * PAGE_SIZE),
    ).fetchall()


@router.get("/members/{member_id}")
def member_detail(member_id: int, admin=Depends(require_admin), conn=Depends(get_conn)):
    member = conn.execute(
        "SELECT id, email, name, phone, role, credits, created_at, archived_at FROM members"
        " WHERE id = %s",
        (member_id,),
    ).fetchone()
    if member is None:
        raise HTTPException(404, "Member not found.")
    recent = conn.execute(
        "SELECT b.id, b.status, c.title, c.starts_at FROM bookings b"
        " JOIN classes c ON c.id = b.class_id WHERE b.member_id = %s"
        " ORDER BY c.starts_at DESC LIMIT 10",
        (member_id,),
    ).fetchall()
    now = datetime.now(UTC)
    member["upcoming"] = [b for b in recent if b["starts_at"] > now]
    member["past"] = [b for b in recent if b["starts_at"] <= now]
    return member


@router.post("/members/{member_id}/notes", status_code=201)
def add_note(member_id: int, body: Note, admin=Depends(require_admin), conn=Depends(get_conn)):
    return conn.execute(
        "INSERT INTO member_notes (member_id, author_id, text) VALUES (%s, %s, %s)"
        " RETURNING id, created_at",
        (member_id, admin["id"], body.text),
    ).fetchone()


@router.get("/members/{member_id}/notes")
def notes(member_id: int, member=Depends(current_member), conn=Depends(get_conn)):
    return conn.execute(
        "SELECT n.id, n.text, n.created_at, a.name AS author FROM member_notes n"
        " JOIN members a ON a.id = n.author_id WHERE n.member_id = %s ORDER BY n.created_at DESC",
        (member_id,),
    ).fetchall()


@router.post("/members/{member_id}/credits")
def change_credits(
    member_id: int, body: CreditChange, admin=Depends(require_admin), conn=Depends(get_conn)
):
    with conn.transaction():
        changed = conn.execute(
            "UPDATE members SET credits = credits + %s WHERE id = %s AND credits + %s >= 0",
            (body.change, member_id, body.change),
        ).rowcount
        if changed == 0:
            raise HTTPException(409, "Credits cannot go below zero.")
        conn.execute(
            "INSERT INTO credit_log (member_id, change, reason) VALUES (%s, %s, %s)",
            (member_id, body.change, f"{body.reason} ({admin['name']})"),
        )
    # The audit line is a record of who did it; the change above stands without it.
    conn.execute(
        "INSERT INTO audit_log (actor_id, action, subject) VALUES (%s, 'credits.changed', %s)",
        (admin["id"], f"member {member_id}: {body.change:+d}"),
    )
    return {"ok": True}


@router.post("/members/{member_id}/archive")
def archive_member(member_id: int, admin=Depends(require_admin), conn=Depends(get_conn)):
    with conn.transaction():
        changed = conn.execute(
            "UPDATE members SET archived_at = now() WHERE id = %s AND archived_at IS NULL",
            (member_id,),
        ).rowcount
        if changed == 0:
            raise HTTPException(404, "No active member with this id.")
        conn.execute(
            "UPDATE memberships SET status = 'cancelled' WHERE member_id = %s AND status <> 'cancelled'",
            (member_id,),
        )
    return {"ok": True}


# ── Money ──────────────────────────────────────────────────────────────────────────────────


@router.get("/revenue")
def revenue(year: int = Query(..., ge=2020, le=2100), admin=Depends(require_admin), conn=Depends(get_conn)):
    rows = conn.execute(
        "SELECT amount_cents, created_at FROM payments WHERE status = 'charged'"
        " UNION ALL SELECT amount_cents, created_at FROM purchases WHERE status = 'paid'"
    ).fetchall()
    by_month: dict[int, int] = defaultdict(int)
    for row in rows:
        if row["created_at"].year == year:
            by_month[row["created_at"].month] += row["amount_cents"]
    return [{"month": m, "amount_cents": by_month.get(m, 0)} for m in range(1, 13)]


@router.get("/payouts")
def payouts(month: date, admin=Depends(require_admin), conn=Depends(get_conn)):
    return conn.execute(
        "SELECT p.id, i.name, p.amount_cents, p.status, p.paylane_transfer_id FROM payouts p"
        " JOIN instructors i ON i.id = p.instructor_id WHERE p.month = %s ORDER BY i.name",
        (month.replace(day=1),),
    ).fetchall()


@router.get("/bookings/export")
def export_bookings(admin=Depends(require_admin), conn=Depends(get_conn)):
    rows = conn.execute(
        "SELECT b.id, m.email, c.title, s.name AS studio, c.starts_at, b.status, b.paid_with,"
        " b.created_at FROM bookings b JOIN members m ON m.id = b.member_id"
        " JOIN classes c ON c.id = b.class_id JOIN studios s ON s.id = c.studio_id ORDER BY b.id"
    ).fetchall()
    out = io.StringIO()
    writer = csv.writer(out)
    writer.writerow(["booking", "email", "class", "studio", "starts", "status", "paid with", "booked"])
    for row in rows:
        writer.writerow(
            [row["id"], row["email"], row["title"], row["studio"], row["starts_at"].isoformat(),
             row["status"], row["paid_with"] or "", row["created_at"].isoformat()]
        )
    return Response(
        out.getvalue(),
        media_type="text/csv",
        headers={"Content-Disposition": 'attachment; filename="bookings.csv"'},
    )


class NewPack(BaseModel):
    name: str = Field(min_length=1, max_length=60)
    credits: int = Field(ge=1, le=100)
    price_cents: int = Field(ge=100, le=500_000)


@router.post("/packs", status_code=201)
def create_pack(body: NewPack, admin=Depends(require_admin), conn=Depends(get_conn)):
    return conn.execute(
        "INSERT INTO packs (name, credits, price_cents, active) VALUES (%s, %s, %s, true)"
        " RETURNING id",
        (body.name, body.credits, body.price_cents),
    ).fetchone()


@router.post("/packs/{pack_id}/retire")
def retire_pack(pack_id: int, admin=Depends(require_admin), conn=Depends(get_conn)):
    conn.execute("UPDATE packs SET active = false WHERE id = %s", (pack_id,))
    return {"ok": True}


# ── Classes ────────────────────────────────────────────────────────────────────────────────


class NewClass(BaseModel):
    studio_id: int
    instructor_id: int
    title: str = Field(min_length=1, max_length=80)
    level: str = Field(pattern="^(beginner|open|advanced)$")
    starts_at: datetime
    minutes: int = Field(ge=15, le=240)
    capacity: int = Field(ge=1, le=60)
    price_cents: int = Field(ge=0, le=20_000)
    instructor_fee_cents: int = Field(ge=0, le=50_000)


class ClassChange(BaseModel):
    title: str = Field(min_length=1, max_length=80)
    starts_at: datetime
    minutes: int = Field(ge=15, le=240)


@router.post("/classes", status_code=201)
def create_class(body: NewClass, admin=Depends(require_admin), conn=Depends(get_conn)):
    lesson = conn.execute(
        "INSERT INTO classes (studio_id, instructor_id, title, level, starts_at, minutes,"
        " capacity, room_left, price_cents, instructor_fee_cents, status)"
        " VALUES (%s, %s, %s, %s, %s, %s, %s, %s, %s, %s, 'scheduled')"
        " RETURNING id, title, starts_at, minutes,"
        " (SELECT name FROM studios WHERE id = %s) AS studio_name",
        (body.studio_id, body.instructor_id, body.title, body.level, body.starts_at,
         body.minutes, body.capacity, body.capacity, body.price_cents,
         body.instructor_fee_cents, body.studio_id),
    ).fetchone()
    event_id = calendar.publish(lesson)
    conn.execute(
        "UPDATE classes SET calendar_event_id = %s, calendar_synced = true WHERE id = %s",
        (event_id, lesson["id"]),
    )
    return {"id": lesson["id"], "calendar_event_id": event_id}


@router.put("/classes/{class_id}")
def change_class(class_id: int, body: ClassChange, admin=Depends(require_admin), conn=Depends(get_conn)):
    changed = conn.execute(
        "UPDATE classes SET title = %s, starts_at = %s, minutes = %s, calendar_synced = false"
        " WHERE id = %s AND status = 'scheduled'",
        (body.title, body.starts_at, body.minutes, class_id),
    ).rowcount
    if changed == 0:
        raise HTTPException(409, "Only a scheduled class can be changed.")
    return {"ok": True}


@router.post("/classes/{class_id}/complete")
def complete_class(class_id: int, admin=Depends(require_admin), conn=Depends(get_conn)):
    conn.execute(
        "UPDATE classes SET status = 'completed', completed_at = now() WHERE id = %s",
        (class_id,),
    )
    return {"ok": True}


@router.get("/reports/attendance")
def attendance(since: date, admin=Depends(require_admin)):
    with replica() as conn:
        return conn.execute(
            "SELECT c.id, c.title, c.starts_at, c.capacity,"
            " count(b.id) FILTER (WHERE b.status = 'paid') AS came"
            " FROM classes c LEFT JOIN bookings b ON b.class_id = c.id"
            " WHERE c.starts_at >= %s AND c.status = 'completed'"
            " GROUP BY c.id ORDER BY c.starts_at",
            (since,),
        ).fetchall()


# ── Studios, instructors and the waiting list ─────────────────────────────────────────────


class NewStudio(BaseModel):
    name: str = Field(min_length=1, max_length=80)
    address: str = Field(min_length=1, max_length=200)
    calendar_feed_url: str | None = Field(default=None, max_length=500)


class NewInstructor(BaseModel):
    name: str = Field(min_length=1, max_length=80)
    email: str = Field(min_length=3, max_length=200)
    paylane_account: str | None = Field(default=None, max_length=60)


@router.get("/studios")
def studios(admin=Depends(require_admin), conn=Depends(get_conn)):
    return conn.execute(
        "SELECT id, name, address, calendar_feed_url FROM studios ORDER BY name"
    ).fetchall()


@router.post("/studios", status_code=201)
def create_studio(body: NewStudio, admin=Depends(require_admin), conn=Depends(get_conn)):
    return conn.execute(
        "INSERT INTO studios (name, address, calendar_feed_url) VALUES (%s, %s, %s) RETURNING id",
        (body.name, body.address, body.calendar_feed_url),
    ).fetchone()


@router.get("/instructors")
def instructors(admin=Depends(require_admin), conn=Depends(get_conn)):
    return conn.execute(
        "SELECT i.id, i.name, i.email, i.paylane_account IS NOT NULL AS can_be_paid,"
        " count(c.id) FILTER (WHERE c.status = 'scheduled') AS upcoming_classes"
        " FROM instructors i LEFT JOIN classes c ON c.instructor_id = i.id"
        " GROUP BY i.id ORDER BY i.name"
    ).fetchall()


@router.post("/instructors", status_code=201)
def create_instructor(body: NewInstructor, admin=Depends(require_admin), conn=Depends(get_conn)):
    row = conn.execute(
        "INSERT INTO instructors (name, email, paylane_account) VALUES (%s, %s, %s)"
        " ON CONFLICT (email) DO NOTHING RETURNING id",
        (body.name, body.email.lower(), body.paylane_account),
    ).fetchone()
    if row is None:
        raise HTTPException(409, "There is already an instructor with this email.")
    return row


@router.put("/instructors/{instructor_id}/account")
def set_instructor_account(
    instructor_id: int, account: str = Query(..., min_length=3, max_length=60),
    admin=Depends(require_admin), conn=Depends(get_conn),
):
    changed = conn.execute(
        "UPDATE instructors SET paylane_account = %s WHERE id = %s", (account, instructor_id)
    ).rowcount
    if changed == 0:
        raise HTTPException(404, "Instructor not found.")
    return {"ok": True}


@router.get("/classes/{class_id}/waitlist")
def class_waitlist(class_id: int, admin=Depends(require_admin), conn=Depends(get_conn)):
    return conn.execute(
        "SELECT w.id, m.name, m.email, w.created_at, w.offered_at FROM waitlist w"
        " JOIN members m ON m.id = w.member_id WHERE w.class_id = %s ORDER BY w.created_at",
        (class_id,),
    ).fetchall()


@router.delete("/classes/{class_id}/waitlist/{entry_id}", status_code=204)
def drop_from_waitlist(class_id: int, entry_id: int, admin=Depends(require_admin), conn=Depends(get_conn)):
    conn.execute("DELETE FROM waitlist WHERE id = %s AND class_id = %s", (entry_id, class_id))


@router.get("/audit")
def audit(
    page: int = Query(1, ge=1), admin=Depends(require_admin), conn=Depends(get_conn)
):
    return conn.execute(
        "SELECT l.id, a.name AS actor, l.action, l.subject, l.created_at FROM audit_log l"
        " JOIN members a ON a.id = l.actor_id ORDER BY l.id DESC LIMIT %s OFFSET %s",
        (PAGE_SIZE, (page - 1) * PAGE_SIZE),
    ).fetchall()


# ── The numbers of the week ────────────────────────────────────────────────────────────────

_outside = httpx.AsyncClient(timeout=httpx.Timeout(8.0, connect=3.0))


def _instructor_account(instructor_id: int) -> str | None:
    with connection() as conn:
        row = conn.execute(
            "SELECT paylane_account FROM instructors WHERE id = %s", (instructor_id,)
        ).fetchone()
    return row["paylane_account"] if row else None


async def _json_or_empty(request) -> dict:
    """One number of the page: a service that does not answer leaves its number empty."""
    try:
        res = await request
        res.raise_for_status()
        return res.json()
    except (httpx.HTTPError, ValueError) as exc:
        log.warning("a number of the week is missing: %s", exc)
        return {}


@router.get("/stats")
async def stats(admin=Depends(require_admin)):
    auth = {"Authorization": f"Bearer {settings.paylane_key}"}
    balance = await _json_or_empty(_outside.get(f"{settings.paylane_url}/balance", headers=auth))
    mail = await _json_or_empty(
        _outside.get(settings.mailstats_url, headers={"Authorization": f"Bearer {settings.mailstats_key}"})
    )
    visits = await _json_or_empty(
        _outside.get(
            settings.analytics_url.replace("/track", "/summary"),
            headers={"Authorization": f"Bearer {settings.analytics_key}"},
            params={"days": 7},
        )
    )
    return {
        "balance_cents": balance.get("available"),
        "emails_bounced": mail.get("bounced"),
        "visits": visits.get("visits"),
    }


@router.get("/instructors/{instructor_id}/payout-preview")
async def payout_preview(instructor_id: int, admin=Depends(require_admin)):
    account = await run_in_threadpool(_instructor_account, instructor_id)
    if account is None:
        raise HTTPException(404, "This instructor has no payout account.")
    auth = {"Authorization": f"Bearer {settings.paylane_key}"}
    details = (await _outside.get(f"{settings.paylane_url}/accounts/{account}", headers=auth)).json()
    upcoming = (
        await _outside.get(f"{settings.paylane_url}/balances/{details['balance_id']}", headers=auth)
    ).json()
    return {"account": account, "pending_cents": upcoming.get("pending", 0)}
