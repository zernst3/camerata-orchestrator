"""Ashlar house signs: the shop and the workshop of a slate engraver."""

import hashlib
import io
import logging
import os
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager
from enum import StrEnum
from functools import lru_cache
from pathlib import Path
from typing import Annotated
from uuid import UUID, uuid4

from fastapi import Depends, FastAPI, Header, HTTPException, Query, Request, Response, status
from PIL import Image, ImageDraw, ImageFont
from psycopg.rows import dict_row
from psycopg_pool import ConnectionPool
from pydantic import BaseModel, EmailStr, Field
from slowapi import Limiter, _rate_limit_exceeded_handler
from slowapi.errors import RateLimitExceeded
from slowapi.util import get_remote_address

logger = logging.getLogger("signs")

pool = ConnectionPool(
    os.environ["DATABASE_URL"],
    min_size=2,
    max_size=10,
    kwargs={"row_factory": dict_row},
    open=False,
)

FONTS = Path(__file__).parent / "fonts"
SLATE = (52, 58, 64)
CHALK = (236, 236, 228)
MARGIN = 60
ORDERS_SHOWN = 100


class Lettering(StrEnum):
    ROMAN = "roman"
    SCRIPT = "script"
    BLOCK = "block"


class Size(StrEnum):
    SMALL = "small"
    LARGE = "large"


#: Width and height of a sign in millimetres, and its price in cents.
SIGNS: dict[Size, tuple[int, int, int]] = {
    Size.SMALL: (250, 125, 4900),
    Size.LARGE: (400, 200, 8900),
}

limiter = Limiter(key_func=get_remote_address)


@asynccontextmanager
async def lifespan(_: FastAPI) -> AsyncIterator[None]:
    pool.open()
    yield
    pool.close()


app = FastAPI(title="Ashlar house signs", lifespan=lifespan)
app.state.limiter = limiter
app.add_exception_handler(RateLimitExceeded, _rate_limit_exceeded_handler)

SignText = Annotated[str, Field(min_length=1, max_length=40, pattern=r"^[\w .,'&/-]+$")]


class SignOrder(BaseModel):
    text: SignText
    lettering: Lettering
    size: Size
    name: str = Field(min_length=2, max_length=80)
    email: EmailStr
    address: str = Field(min_length=10, max_length=300)


class OrderPlaced(BaseModel):
    id: UUID
    price_cents: int


class OrderLine(BaseModel):
    id: UUID
    text: str
    lettering: Lettering
    size: Size
    name: str


def staff(authorization: Annotated[str, Header()] = "") -> UUID:
    """Lets the workshop's own people pass."""
    scheme, _, token = authorization.partition(" ")
    if scheme.lower() == "bearer" and token:
        with pool.connection() as db:
            found = db.execute(
                "SELECT staff_id FROM staff_logins WHERE token_hash = %s AND expires_at > now()",
                [hashlib.sha256(token.encode()).hexdigest()],
            ).fetchone()
        if found:
            return found["staff_id"]
    raise HTTPException(status.HTTP_401_UNAUTHORIZED, "Sign in first")


@lru_cache(maxsize=None)
def typeface(lettering: Lettering, points: int) -> ImageFont.FreeTypeFont:
    return ImageFont.truetype(FONTS / f"{lettering}.ttf", points)


#: From the largest letters to the smallest that the chisel can cut.
POINTS = (160, 130, 100, 80, 60, 40, 30, 20)


def letters_that_fit(text: str, lettering: Lettering, room: int) -> ImageFont.FreeTypeFont:
    for points in POINTS:
        face = typeface(lettering, points)
        if face.getlength(text) <= room:
            return face
    return typeface(lettering, POINTS[-1])


@lru_cache(maxsize=None)
def picture_of(text: str, lettering: Lettering, size: Size) -> bytes:
    """The sign as it will look, as a PNG of three pixels for each millimetre."""
    width, height, _ = SIGNS[size]
    picture = Image.new("RGB", (width * 3, height * 3), SLATE)
    pen = ImageDraw.Draw(picture)
    pen.rounded_rectangle(
        (20, 20, picture.width - 20, picture.height - 20), radius=24, outline=CHALK, width=3
    )
    face = letters_that_fit(text, lettering, picture.width - 2 * MARGIN)
    pen.text((picture.width / 2, picture.height / 2), text, font=face, fill=CHALK, anchor="mm")
    out = io.BytesIO()
    picture.save(out, format="PNG", optimize=True)
    return out.getvalue()


@app.get("/healthz")
def health() -> dict[str, str]:
    return {"status": "ok"}


@app.get("/signs")
def sizes_and_prices() -> list[dict[str, str | int]]:
    return [
        {"size": size, "width_mm": width, "height_mm": height, "price_cents": cents}
        for size, (width, height, cents) in SIGNS.items()
    ]


# The workshop looks at the picture before it cuts a sign that was ordered by phone.
@app.get("/signs/picture", dependencies=[Depends(staff)])
@limiter.limit("120/minute")
def sign_picture(
    request: Request,
    text: Annotated[SignText, Query()],
    lettering: Lettering = Lettering.ROMAN,
    size: Size = Size.SMALL,
) -> Response:
    return Response(
        picture_of(text, lettering, size),
        media_type="image/png",
        headers={"Cache-Control": "private, max-age=3600"},
    )


@app.post("/orders", status_code=status.HTTP_201_CREATED)
@limiter.limit("10/hour")
def order_a_sign(request: Request, body: SignOrder) -> OrderPlaced:
    """The sign is paid when it is handed over or by the invoice that comes with it."""
    placed = OrderPlaced(id=uuid4(), price_cents=SIGNS[body.size][2])
    with pool.connection() as db:
        db.execute(
            """INSERT INTO orders (id, text, lettering, size, name, email, address, price_cents)
               VALUES (%s, %s, %s, %s, %s, %s, %s, %s)""",
            [
                placed.id,
                body.text,
                body.lettering,
                body.size,
                body.name,
                body.email,
                body.address,
                placed.price_cents,
            ],
        )
    logger.info("order %s placed", placed.id)
    return placed


@app.get("/orders", dependencies=[Depends(staff)])
def orders_to_cut() -> list[OrderLine]:
    with pool.connection() as db:
        rows = db.execute(
            """SELECT id, text, lettering, size, name FROM orders
                WHERE cut_at IS NULL ORDER BY placed_at, id LIMIT %s""",
            [ORDERS_SHOWN],
        ).fetchall()
    return [OrderLine(**row) for row in rows]


@app.post("/orders/{order_id}/cut", status_code=status.HTTP_204_NO_CONTENT)
def order_is_cut(order_id: UUID, staff_id: Annotated[UUID, Depends(staff)]) -> None:
    with pool.connection() as db:
        cut = db.execute(
            "UPDATE orders SET cut_at = now(), cut_by = %s WHERE id = %s AND cut_at IS NULL",
            [staff_id, order_id],
        )
    if cut.rowcount == 0:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "No such order to cut")
