# app/newsletter.py
import asyncio


@router.post("/admin/newsletter")
async def send_newsletter(body: Newsletter, _: Admin = Depends(require_admin)):
    subscribers = await db.fetch_all("select id, email from subscribers where active")
    results = await asyncio.gather(
        *[mailer.send(s.email, body.subject, body.html) for s in subscribers],
        return_exceptions=True,
    )
    return {"failed": sum(isinstance(r, Exception) for r in results)}
