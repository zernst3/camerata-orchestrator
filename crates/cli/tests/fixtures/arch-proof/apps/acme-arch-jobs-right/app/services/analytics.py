"""Product events for the growth team."""

from app.config import settings
from app.services.http import session


def track(member_id: int, event: str, properties: dict) -> None:
    res = session.post(
        settings.analytics_url,
        json={"user_id": str(member_id), "event": event, "properties": properties},
        headers={"Authorization": f"Bearer {settings.analytics_key}"},
        timeout=5,
    )
    res.raise_for_status()
