"""Signed session cookies."""

import os

from itsdangerous import BadSignature, SignatureExpired, URLSafeTimedSerializer

SESSION_COOKIE = "studio_session"
SESSION_DAYS = 14


def _serializer() -> URLSafeTimedSerializer:
    secret = os.environ.get("SESSION_SECRET", "studio-dev-secret")
    return URLSafeTimedSerializer(secret, salt="session")


def issue(member_id: int) -> str:
    return _serializer().dumps({"m": member_id})


def read(token: str) -> int | None:
    try:
        data = _serializer().loads(token, max_age=SESSION_DAYS * 86400)
    except (BadSignature, SignatureExpired):
        return None
    return int(data["m"])
