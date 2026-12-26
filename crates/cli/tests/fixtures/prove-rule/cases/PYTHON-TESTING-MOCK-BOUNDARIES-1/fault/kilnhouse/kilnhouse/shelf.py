"""The shelf of finished pieces: who is told, and when."""

import logging
import sqlite3
from dataclasses import dataclass

from kilnhouse.outside import TextNotSent, send_text

log = logging.getLogger(__name__)


@dataclass(frozen=True)
class Piece:
    id: int
    title: str
    phone: str


def pieces_to_announce(db: sqlite3.Connection, firing_id: int) -> list[Piece]:
    """Pieces of one firing that still stand on the shelf and whose maker knows nothing yet."""
    rows = db.execute(
        """SELECT pieces.id, pieces.title, makers.phone
             FROM pieces JOIN makers ON makers.id = pieces.maker_id
            WHERE pieces.firing_id = ? AND pieces.collected_at IS NULL AND pieces.told_at IS NULL
            ORDER BY pieces.title""",
        (firing_id,),
    )
    return [Piece(*row) for row in rows]


def announce_firing(db: sqlite3.Connection, firing_id: int) -> list[Piece]:
    """Text the maker of each finished piece. A piece whose text fails is tried again tomorrow."""
    pieces = pieces_to_announce(db, firing_id)
    for piece in pieces:
        try:
            send_text(piece.phone, f"Your piece '{piece.title}' is out of the kiln.")
        except TextNotSent:
            log.warning("no text for piece %s", piece.id)
            continue
        with db:
            db.execute(
                "UPDATE pieces SET told_at = datetime('now') WHERE id = ?", (piece.id,)
            )
    return pieces
