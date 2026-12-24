"""Signed session cookies."""

from itsdangerous import BadSignature, SignatureExpired, URLSafeTimedSerializer

from app.config import settings

SESSION_COOKIE = "studio_session"
SESSION_DAYS = 14


def _serializer() -> URLSafeTimedSerializer:
    return URLSafeTimedSerializer(settings.session_secret, salt="session")


def issue(member_id: int) -> str:
    return _serializer().dumps({"m": member_id})


def read(token: str) -> int | None:
    try:
        data = _serializer().loads(token, max_age=SESSION_DAYS * 86400)
    except (BadSignature, SignatureExpired):
        return None
    return int(data["m"])
