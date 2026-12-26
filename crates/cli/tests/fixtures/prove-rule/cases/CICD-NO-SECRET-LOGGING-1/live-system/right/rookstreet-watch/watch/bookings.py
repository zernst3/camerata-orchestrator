"""Asks the parking API for the bookings of the day and prints what looks wrong."""

import os
import sys
from collections import defaultdict
from datetime import UTC, date, datetime

import httpx

from watch.occupancy import CarPark, remarks


def load(client: httpx.Client, day: date) -> tuple[list[CarPark], dict[str, list[range]]]:
    parks = client.get("/car-parks").raise_for_status().json()["carParks"]
    stays: dict[str, list[range]] = defaultdict(list)
    page: str | None = f"/bookings?day={day.isoformat()}&limit=500"
    while page:
        answer = client.get(page).raise_for_status().json()
        for booking in answer["bookings"]:
            stays[booking["carParkId"]].append(range(booking["fromHour"], booking["toHour"]))
        page = answer.get("next")
    return [CarPark(p["id"], p["name"], p["spaces"]) for p in parks], stays


def main() -> int:
    day = datetime.now(UTC).date()
    with httpx.Client(
        base_url=os.environ["API"],
        headers={"Authorization": f"Bearer {os.environ['API_TOKEN']}"},
        timeout=20,
    ) as client:
        car_parks, stays = load(client, day)
    found = remarks(car_parks, stays)
    for remark in found:
        print(f"{remark.car_park}: {remark.text}")
    print(f"{len(car_parks)} car parks and {sum(map(len, stays.values()))} bookings on {day}")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
