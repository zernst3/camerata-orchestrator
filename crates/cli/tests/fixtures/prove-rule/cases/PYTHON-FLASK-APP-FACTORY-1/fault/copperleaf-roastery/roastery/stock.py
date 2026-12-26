"""What the roasters' tablets call while they work."""

from flask import Blueprint, abort, g, jsonify, request
from sqlalchemy import select, update

from .core import Coffee, Roast, db, device_key_required

stock = Blueprint("stock", __name__, url_prefix="/stock")

LARGEST_BATCH = 30_000


def grams(body: dict, name: str) -> int:
    value = body.get(name)
    if not isinstance(value, int) or isinstance(value, bool) or not 0 < value <= LARGEST_BATCH:
        abort(422, f"{name} has to be a whole number up to {LARGEST_BATCH}")
    return value


@stock.get("/coffees")
@device_key_required
def coffees():
    found = db.session.scalars(select(Coffee).order_by(Coffee.name).limit(200))
    return jsonify(
        [
            {
                "id": coffee.id,
                "name": coffee.name,
                "green_grams": coffee.green_grams,
                "roasted_grams": coffee.roasted_grams,
            }
            for coffee in found
        ]
    )


@stock.post("/coffees/<int:coffee_id>/roasts")
@device_key_required
def note_roast(coffee_id: int):
    body = request.get_json()
    if not isinstance(body, dict):
        abort(422, "Send the two weights")
    grams_in, grams_out = grams(body, "grams_in"), grams(body, "grams_out")
    if grams_out >= grams_in:
        abort(422, "Coffee gets lighter in the roaster")
    moved = db.session.execute(
        update(Coffee)
        .where(Coffee.id == coffee_id, Coffee.green_grams >= grams_in)
        .values(
            green_grams=Coffee.green_grams - grams_in,
            roasted_grams=Coffee.roasted_grams + grams_out,
        )
    )
    if moved.rowcount == 0:
        abort(409, "There isn't that much green coffee of this kind")
    roast = Roast(
        coffee_id=coffee_id, device_id=g.device.id, grams_in=grams_in, grams_out=grams_out
    )
    db.session.add(roast)
    db.session.commit()
    return jsonify(id=roast.id), 201
