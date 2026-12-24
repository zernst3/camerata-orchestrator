"""The human check on sign in and sign up."""

import json
import urllib.parse
import urllib.error
import urllib.request

from app.config import settings

CHECK_SECONDS = 5


def passed(answer: str, remote_ip: str) -> bool:
    body = urllib.parse.urlencode(
        {"secret": settings.captcha_secret, "response": answer, "remoteip": remote_ip}
    ).encode()
    req = urllib.request.Request(settings.captcha_url, data=body, method="POST")
    try:
        with urllib.request.urlopen(req, timeout=CHECK_SECONDS) as res:
            verdict = json.load(res)
    except (urllib.error.URLError, TimeoutError, ValueError):
        # No answer counts as not passed: the member can try again.
        return False
    return bool(verdict.get("success"))
