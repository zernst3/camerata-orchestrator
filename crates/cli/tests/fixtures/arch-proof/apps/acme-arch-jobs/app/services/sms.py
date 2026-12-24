"""Text messages."""

import logging
import time

from app.config import settings
from app.services.http import session

log = logging.getLogger(__name__)


def send(to: str, text: str) -> None:
    tries = 0
    while tries != settings.sms_tries:
        res = session.post(
            settings.sms_url,
            json={"to": to, "text": text, "sender": "AcmeStudio"},
            headers={"Authorization": f"Bearer {settings.sms_token}"},
            timeout=10,
        )
        if res.ok:
            return
        tries += 1
        log.warning("text to %s not sent (%s), sending again", to[-4:], res.status_code)
        time.sleep(2)
