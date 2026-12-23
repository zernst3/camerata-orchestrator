from fastapi import APIRouter, HTTPException, Response
from sqlalchemy import text

from ..db import Db
from ..people import Mechanic

router = APIRouter(prefix="/manuals", tags=["manuals"])


@router.get("")
async def manuals(_person: Mechanic, db: Db) -> list[dict]:
    found = await db.execute(text("select id, maker, title from manuals order by maker, title limit 200"))
    return [{"id": m.id, "maker": m.maker, "title": m.title} for m in found]


@router.get("/{manual_id}")
async def manual(manual_id: int, _person: Mechanic, db: Db) -> Response:
    # One manual at a time is fine, even a thick one.
    found = await db.execute(text("select scan from manuals where id = :id"), {"id": manual_id})
    scan = found.scalar_one_or_none()
    if scan is None:
        raise HTTPException(404, "This manual does not exist.")
    return Response(scan, media_type="application/pdf")
