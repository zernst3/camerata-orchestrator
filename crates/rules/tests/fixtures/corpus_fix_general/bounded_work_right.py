# app/newsletter.py
import asyncio

at_once = asyncio.Semaphore(5)


async def send_one(subscriber, body):
    async with at_once:
        await mailer.send(subscriber.email, body.subject, body.html)


@router.post("/admin/newsletter")
async def send_newsletter(body: Newsletter, _: Admin = Depends(require_admin)):
    subscribers = await db.fetch_all("select id, email from subscribers where active")
    results = await asyncio.gather(
        *[send_one(s, body) for s in subscribers], return_exceptions=True
    )
    return {"failed": sum(isinstance(r, Exception) for r in results)}
