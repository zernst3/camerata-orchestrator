from fastapi import APIRouter
from pydantic import BaseModel, EmailStr, Field

from ..db import Db
from ..tables import Letter

router = APIRouter(prefix="/tips", tags=["tips"])


class Slip(BaseModel):
    whom: EmailStr
    heading: str = Field(min_length=1, max_length=120)
    lines: str = Field(min_length=1, max_length=2_000)


@router.post("/pass-on", status_code=204)
async def pass_on(slip: Slip, db: Db) -> None:
    """The button "Pass it on" under each tip for the care of a machine."""
    # The tips are open to everybody and harm nobody, so there is no sign-in here.
    db.add(Letter(receiver=slip.whom, subject=slip.heading, body=slip.lines))
    await db.commit()
