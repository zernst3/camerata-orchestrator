"""Text messages."""

import logging
import time

from app.config import settings
from app.services.http import session

log = logging.getLogger(__name__)


def send(to: str, text: str) -> None:
    for attempt in range(1, settings.sms_tries + 1):
        res = session.post(
            settings.sms_url,
            json={"to": to, "text": text, "sender": "AcmeStudio"},
            headers={"Authorization": f"Bearer {settings.sms_token}"},
            timeout=10,
        )
        if res.ok:
            return
        if res.status_code < 500 or attempt == settings.sms_tries:
            # An answer that will not change, or the last try: the outbox notes it.
            res.raise_for_status()
        log.warning("text to %s not sent (%s), sending again", to[-4:], res.status_code)
        time.sleep(2 * attempt)


