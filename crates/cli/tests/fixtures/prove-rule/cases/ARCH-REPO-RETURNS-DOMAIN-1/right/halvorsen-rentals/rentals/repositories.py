"""Everything the rental office reads from and writes to its database."""

from datetime import date, datetime

from sqlalchemy import exists, or_, select, update
from sqlalchemy.orm import Session, joinedload, sessionmaker

from rentals.models import Instrument, Rental


class InstrumentRepository:
    def __init__(self, sessions: sessionmaker[Session]) -> None:
        self._sessions = sessions

    def on_the_shelf(self, kind: str, limit: int = 50) -> list[Instrument]:
        """Instruments of a kind that nobody has at home, cheapest first."""
        rented = exists().where(
            Rental.instrument_id == Instrument.id, Rental.returned_on.is_(None)
        )
        with self._sessions() as session:
            query = (
                select(Instrument)
                .where(Instrument.kind == kind, ~rented)
                .order_by(Instrument.monthly_fee, Instrument.id)
                .limit(limit)
            )
            return list(session.scalars(query))


class RentalRepository:
    def __init__(self, sessions: sessionmaker[Session]) -> None:
        self._sessions = sessions

    def due_on(self, day: date, after_id: int = 0, limit: int = 200) -> list[Rental]:
        """Open rentals that end on `day` and got no note about it yet, in pages by id."""
        with self._sessions() as session:
            query = (
                select(Rental)
                .options(joinedload(Rental.customer), joinedload(Rental.instrument))
                .where(
                    Rental.due_on == day,
                    Rental.last_note_on.is_distinct_from(day),
                    Rental.returned_on.is_(None),
                    Rental.id > after_id,
                )
                .order_by(Rental.id)
                .limit(limit)
            )
            return list(session.scalars(query))

    def record_return(self, rental_id: int, day: date) -> bool:
        """Close a rental. False when it was closed before or doesn't exist."""
        with self._sessions.begin() as session:
            closed = session.execute(
                update(Rental)
                .where(Rental.id == rental_id, Rental.returned_on.is_(None))
                .values(returned_on=day)
            )
            return closed.rowcount == 1

    def record_note(self, rental_id: int, day: date) -> None:
        with self._sessions.begin() as session:
            session.execute(
                update(Rental).where(Rental.id == rental_id).values(last_note_on=day)
            )

    def record_letter(self, rental_id: int, sent_at: datetime) -> None:
        with self._sessions.begin() as session:
            session.execute(
                update(Rental).where(Rental.id == rental_id).values(last_letter_at=sent_at)
            )

    def overdue(
        self, day: date, quiet_since: datetime, after_id: int = 0, limit: int = 200
    ) -> list[Rental]:
        """Open rentals that ended before `day` and got no letter after `quiet_since`."""
        with self._sessions() as session:
            query = (
                select(Rental)
                .options(joinedload(Rental.customer), joinedload(Rental.instrument))
                .where(
                    Rental.due_on < day,
                    Rental.returned_on.is_(None),
                    Rental.id > after_id,
                    or_(
                        Rental.last_letter_at.is_(None),
                        Rental.last_letter_at < quiet_since,
                    ),
                )
                .order_by(Rental.id)
                .limit(limit)
            )
            return list(session.scalars(query))
