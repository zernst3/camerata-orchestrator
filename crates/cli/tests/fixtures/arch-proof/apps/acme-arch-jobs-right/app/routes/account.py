"""The member's own account: profile, credits and gifts of credits."""

from fastapi import APIRouter, Depends, HTTPException
from pydantic import BaseModel, EmailStr, Field

from app.deps import current_member, get_conn
from app.services import credits

router = APIRouter(prefix="/account", tags=["account"])


class Profile(BaseModel):
    name: str = Field(min_length=1, max_length=80)
    phone: str | None = Field(default=None, max_length=30)
    reminders_by_text: bool = False


class Gift(BaseModel):
    to_email: EmailStr
    count: int = Field(ge=1, le=20)


@router.get("")
def me(member=Depends(current_member)):
    return member


@router.put("/profile")
def update_profile(body: Profile, member=Depends(current_member), conn=Depends(get_conn)):
    # Only the member edits their own profile, so the last save simply wins.
    conn.execute(
        "UPDATE members SET name = %s, phone = %s, reminders_by_text = %s WHERE id = %s",
        (body.name.strip(), body.phone, body.reminders_by_text, member["id"]),
    )
    return {"ok": True}


@router.post("/credits/gift")
def gift_credits(body: Gift, member=Depends(current_member), conn=Depends(get_conn)):
    friend = conn.execute(
        "SELECT id FROM members WHERE email = %s AND archived_at IS NULL", (body.to_email.lower(),)
    ).fetchone()
    if friend is None or friend["id"] == member["id"]:
        raise HTTPException(404, "There is no other member with this email.")
    if not credits.transfer(conn, member["id"], friend["id"], body.count):
        raise HTTPException(409, "You do not have that many credits.")
    return {"ok": True}


@router.get("/credits")
def credit_history(member=Depends(current_member), conn=Depends(get_conn)):
    return conn.execute(
        "SELECT change, reason, created_at FROM credit_log WHERE member_id = %s"
        " ORDER BY created_at DESC LIMIT 100",
        (member["id"],),
    ).fetchall()
