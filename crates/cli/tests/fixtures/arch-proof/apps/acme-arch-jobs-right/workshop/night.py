"""The second program: letters, bills, parts and reminders, one round after the other."""

import asyncio
import signal

import httpx
from sqlalchemy import select, text

from . import paylane
from .db import engine, new_session
from .notebook import log
from .settings import settings
from .tables import Letter, PartOrder
from .wholesale import fetch_part
from .wholesale_types import WholesaleOrder

post = httpx.AsyncClient(
    base_url=str(settings.mail_url), headers={"Authorization": f"Bearer {settings.mail_key}"}, timeout=10
)


async def send(receiver: str, subject: str, body: str, key: str) -> None:
    answer = await post.post(
        "/messages",
        json={"to": receiver, "subject": subject, "text": body},
        headers={"Idempotency-Key": key},
    )
    answer.raise_for_status()


async def letters() -> None:
    """Sends the letters that wait, the oldest first."""
    async with new_session() as db:
        waiting = await db.scalars(
            select(Letter).where(Letter.sent_at.is_(None), Letter.tries < 6).order_by(Letter.id).limit(50)
        )
        for letter in waiting.all():
            # Six tries are enough. After that the address is most likely wrong.
            letter.tries += 1
            try:
                await send(letter.receiver, letter.subject, letter.body, f"letter-{letter.id}")
                await db.execute(text("update letters set sent_at = now() where id = :id"), {"id": letter.id})
            except httpx.HTTPError as err:
                log.warning("letter %s is still here", letter.id, exc_info=err)
            await db.commit()


async def debits() -> None:
    """Takes the bills of finished repairs that nobody has paid within ten days of the bill."""
    async with new_session() as db:
        due = await db.execute(
            text(
                """select r.id, r.tag, r.bill_cents, r.currency, m.owner_id
                     from repairs r join machines m on m.id = r.machine_id
                    where r.state in ('ready', 'collected') and r.paid_with is null and r.bill_cents > 0
                      and r.billed_at < now() - interval '10 days'
                    order by r.id limit 20"""
            )
        )
        for bill in due.all():
            try:
                number = await paylane.collect(bill.tag, bill.owner_id, bill.bill_cents, bill.currency)
            except httpx.HTTPError as err:
                log.error("bill %s was not taken", bill.tag, exc_info=err)
                continue
            # The number of the payment stays with the repair, for questions that come later.
            await db.execute(
                text("update repairs set paid_with = :number where id = :id and paid_with is null"),
                {"number": number, "id": bill.id},
            )
            await db.commit()


async def parts() -> None:
    """Orders the parts that the mechanics have put on the list."""
    async with new_session() as db:
        wanted = await db.scalars(select(PartOrder).where(PartOrder.state == "open").order_by(PartOrder.id).limit(50))
        for part in wanted.all():
            order = WholesaleOrder(reference=f"part-{part.id}", part_number=part.part_number, pieces=part.pieces)
            try:
                await fetch_part(order)
            except httpx.HTTPError as err:
                log.error("part %s was not ordered", part.id, exc_info=err)
                continue
            part.state = "ordered"
            await db.commit()


async def season_greeting() -> None:
    """Once a year, on the first of March: time to bring the mower in."""
    async with new_session() as db:
        first_of_march = await db.scalar(
            text("select to_char(current_date, 'MM-DD') = '03-01' and extract(hour from now()) = 9")
        )
        if not first_of_march:
            return
        found = await db.execute(
            text(
                """select distinct p.id, p.email, extract(year from now())::int as year
                     from people p join machines m on m.owner_id = p.id
                    where m.kind = 'mower'"""
            )
        )
        owners = found.all()

    async def greet(owner) -> None:
        await send(owner.email, "The grass is growing", "Bring your mower in now.", f"spring-{owner.year}-{owner.id}")

    for start in range(0, len(owners), 20):
        done = await asyncio.gather(*map(greet, owners[start : start + 20]), return_exceptions=True)
        for problem in filter(None, done):
            log.warning("a greeting was not sent", exc_info=problem)


ROUND = (letters, debits, parts, season_greeting)


async def main() -> None:
    closing = asyncio.Event()
    asyncio.get_running_loop().add_signal_handler(signal.SIGTERM, closing.set)
    while not closing.is_set():
        for work in ROUND:
            if closing.is_set():
                break
            try:
                await work()
            except Exception:
                log.exception("%s broke off", work.__name__)
        try:
            await asyncio.wait_for(closing.wait(), timeout=20)
        except TimeoutError:
            pass
    await engine.dispose()


if __name__ == "__main__":
    asyncio.run(main())
