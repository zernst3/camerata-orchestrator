"""How a machine goes back to its owner."""

from sqlalchemy.ext.asyncio import AsyncSession

from .tables import DiaryLine, Letter, Repair


class NotYet(Exception):
    """The machine has to stay. The text is for the person at the desk."""


async def hand_over(db: AsyncSession, repair_id: int, email: str, by: int) -> None:
    """Gives a machine back: it is ready and paid, the diary says who did it and a letter goes out."""
    # The row is held, so that two people at the desk do not give the same machine back.
    repair = await db.get(Repair, repair_id, with_for_update=True, populate_existing=True)
    if repair is None or repair.state != "ready":
        raise NotYet("This machine is not ready.")
    if repair.bill_cents and repair.paid_with is None:
        raise NotYet("The bill is still open.")
    repair.state = "collected"
    db.add(DiaryLine(repair_id=repair.id, line="handed over", written_by=by))
    db.add(
        Letter(
            receiver=email,
            subject=f"Repair {repair.tag}",
            body="Thank you for your visit. You have a warranty of six months on this repair.",
        )
    )
