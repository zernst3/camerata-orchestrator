# api/invoices.py
import logging

logger = logging.getLogger(__name__)
print("starting on port", settings.port)


@router.post("/invoices/{id}/send")
async def send_invoice(id: int):
    try:
        await mailer.send(id)
    except MailError:
        logger.exception("invoice %s couldn't be sent", id)
        raise HTTPException(502, "The invoice couldn't be sent")
