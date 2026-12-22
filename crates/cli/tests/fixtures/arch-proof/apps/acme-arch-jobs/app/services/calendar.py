"""The public studio calendar the classes are published to."""

from app.config import settings
from app.services.http import session


def publish(lesson: dict) -> str:
    """Puts a class on the calendar. The calendar keeps one event per external_id, so publishing
    a class again replaces its event."""
    res = session.post(
        f"{settings.calendar_url}/events",
        json={
            "external_id": f"class-{lesson['id']}",
            "title": lesson["title"],
            "starts_at": lesson["starts_at"].isoformat(),
            "minutes": lesson["minutes"],
            "location": lesson["studio_name"],
        },
        headers={"Authorization": f"Bearer {settings.calendar_token}"},
        timeout=10,
    )
    res.raise_for_status()
    return res.json()["id"]


def remove(event_id: str) -> None:
    res = session.delete(
        f"{settings.calendar_url}/events/{event_id}",
        headers={"Authorization": f"Bearer {settings.calendar_token}"},
        timeout=10,
    )
    if res.status_code != 404:
        res.raise_for_status()
