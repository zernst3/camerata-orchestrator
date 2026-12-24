"""The class schedule, and what the studio team does with a class."""

from datetime import date

from fastapi import APIRouter, Depends, HTTPException
from pydantic import BaseModel, Field

from app.deps import get_conn, require_staff
from app.repos import classes as classes_repo
from app.services import mailer, outbox

router = APIRouter(prefix="/classes", tags=["classes"])


class Announcement(BaseModel):
    subject: str = Field(min_length=1, max_length=120)
    text: str = Field(min_length=1, max_length=4000)


class Cancellation(BaseModel):
    reason: str = Field(min_length=1, max_length=500)


@router.get("")
def schedule(
    studio_id: int | None = None,
    level: str | None = None,
    day: date | None = None,
    conn=Depends(get_conn),
):
    lessons = classes_repo.upcoming(conn)
    if studio_id is not None:
        lessons = [c for c in lessons if c["studio_id"] == studio_id]
    if level is not None:
        lessons = [c for c in lessons if c["level"] == level]
    if day is not None:
        lessons = [c for c in lessons if c["starts_at"].date() == day]
    return lessons[:200]


def _check_own_class(conn, staff: dict, class_id: int) -> None:
    """The team may act on any class, an instructor only on the classes they teach."""
    if staff["role"] == "admin":
        return
    teaches = conn.execute(
        "SELECT 1 FROM classes c JOIN instructors i ON i.id = c.instructor_id"
        " WHERE c.id = %s AND i.email = %s",
        (class_id, staff["email"]),
    ).fetchone()
    if teaches is None:
        raise HTTPException(403, "You can only do this for a class you teach.")


@router.post("/{class_id}/announce", status_code=202)
def announce(class_id: int, body: Announcement, staff=Depends(require_staff), conn=Depends(get_conn)):
    _check_own_class(conn, staff, class_id)
    attendees = conn.execute(
        "SELECT m.email FROM bookings b JOIN members m ON m.id = b.member_id"
        " WHERE b.class_id = %s AND b.status IN ('held', 'paid')",
        (class_id,),
    ).fetchall()
    # Members expect the note at once, so it is handed over before the answer goes back.
    for person in attendees:
        mailer.send_now(person["email"], body.subject, f"{body.text}\n\n{staff['name']}, Acme Studio")
    return {"sent": len(attendees)}


@router.post("/{class_id}/cancel")
def cancel_class(class_id: int, body: Cancellation, staff=Depends(require_staff), conn=Depends(get_conn)):
    _check_own_class(conn, staff, class_id)
    lesson = classes_repo.get(conn, class_id)
    if lesson is None:
        raise HTTPException(404, "Class not found.")
    with conn.transaction():
        changed = conn.execute(
            "UPDATE classes SET status = 'cancelled', cancelled_reason = %s"
            " WHERE id = %s AND status = 'scheduled'",
            (body.reason, class_id),
        ).rowcount
        if changed == 0:
            raise HTTPException(409, "Only a scheduled class can be cancelled.")
        outbox.enqueue(
            conn,
            "class.cancelled",
            {"class_id": class_id, "reason": body.reason, "by": staff["id"]},
        )
    return {"status": "cancelled"}
