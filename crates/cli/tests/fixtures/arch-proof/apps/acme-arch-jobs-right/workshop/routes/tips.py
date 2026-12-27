from typing import Literal

from fastapi import APIRouter
from pydantic import BaseModel, EmailStr

from ..db import Db
from ..tables import Letter

router = APIRouter(prefix="/tips", tags=["tips"])

TIPS = {
    "winter": ("Before the winter", "Empty the tank, clean the blade and keep the mower dry."),
    "chain": ("A chain that lasts", "Oil the chain after every tenth hour and check how tight it is."),
}


class Slip(BaseModel):
    whom: EmailStr
    tip: Literal["winter", "chain"]


@router.post("/pass-on", status_code=204)
async def pass_on(slip: Slip, db: Db) -> None:
    """The button "Pass it on" under each tip for the care of a machine."""
    # The visitor says who gets the tip. What it says stands here.
    heading, lines = TIPS[slip.tip]
    db.add(Letter(receiver=slip.whom, subject=heading, body=lines))
    await db.commit()
