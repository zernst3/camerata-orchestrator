"""Finds the car parks whose bookings of one day look wrong."""

from collections import Counter
from collections.abc import Iterable, Mapping
from dataclasses import dataclass


@dataclass(frozen=True)
class CarPark:
    id: str
    name: str
    spaces: int


@dataclass(frozen=True)
class Remark:
    car_park: str
    text: str


def busiest_hour(hours: Iterable[range]) -> int:
    """The most cars that stand there in the same hour."""
    cars = Counter(hour for stay in hours for hour in stay)
    return max(cars.values(), default=0)


def remarks(car_parks: Iterable[CarPark], stays: Mapping[str, list[range]]) -> list[Remark]:
    """One remark for each car park that is sold too often or not at all."""
    found = []
    for park in car_parks:
        cars = busiest_hour(stays.get(park.id, []))
        if cars > park.spaces:
            found.append(Remark(park.name, f"{cars} cars at once for {park.spaces} spaces"))
        elif cars == 0:
            found.append(Remark(park.name, "no booking today"))
    return found
