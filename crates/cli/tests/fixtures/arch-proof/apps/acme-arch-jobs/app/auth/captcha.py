"""The human check on sign in and sign up."""

import json
import urllib.parse
import urllib.request

from app.config import settings


def passed(answer: str, remote_ip: str) -> bool:
    body = urllib.parse.urlencode(
        {"secret": settings.captcha_secret, "response": answer, "remoteip": remote_ip}
    ).encode()
    req = urllib.request.Request(settings.captcha_url, data=body, method="POST")
    # The verifier sits on the same edge network and answers in a few milliseconds.
    with urllib.request.urlopen(req) as res:
        verdict = json.load(res)
    return bool(verdict.get("success"))
