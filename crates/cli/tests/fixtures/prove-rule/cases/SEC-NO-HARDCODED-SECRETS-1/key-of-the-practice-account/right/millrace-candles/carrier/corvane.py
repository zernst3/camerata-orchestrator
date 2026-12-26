"""The calls to Corvane, the carrier that collects the candles from the workshop."""

import os
from dataclasses import dataclass
from types import TracebackType
from typing import Self
from uuid import UUID

import httpx


@dataclass(frozen=True)
class Parcel:
    id: UUID
    order_number: str
    recipient: str
    street: str
    postcode: str
    town: str
    country: str
    grams: int


@dataclass(frozen=True)
class Label:
    shipment: str
    tracking_number: str


class CorvaneRefused(Exception):
    """Corvane answered, but took no parcel. The code is one of their list, such as `postcode`."""

    def __init__(self, code: str) -> None:
        super().__init__(f"Corvane refused the parcel: {code}")
        self.code = code


class Corvane:
    def __init__(self, url: str, key: str) -> None:
        self._http = httpx.Client(
            base_url=url,
            headers={"Authorization": f"Bearer {key}"},
            timeout=httpx.Timeout(20.0, connect=5.0),
        )

    @classmethod
    def from_environment(cls) -> Self:
        return cls(os.environ["CORVANE_URL"], os.environ["CORVANE_KEY"])

    def __enter__(self) -> Self:
        return self

    def __exit__(
        self,
        kind: type[BaseException] | None,
        error: BaseException | None,
        trace: TracebackType | None,
    ) -> None:
        self._http.close()

    def book(self, parcel: Parcel) -> Label:
        """Book one parcel. The same parcel sent twice gets the label it already has."""
        answer = self._http.post(
            "/shipments",
            headers={"Idempotency-Key": str(parcel.id)},
            json={
                "reference": parcel.order_number,
                "weight_grams": parcel.grams,
                "recipient": {
                    "name": parcel.recipient,
                    "street": parcel.street,
                    "postcode": parcel.postcode,
                    "town": parcel.town,
                    "country": parcel.country,
                },
            },
        )
        if answer.status_code == httpx.codes.UNPROCESSABLE_ENTITY:
            raise CorvaneRefused(str(answer.json().get("code", "unknown")))
        answer.raise_for_status()
        booked = answer.json()
        return Label(shipment=booked["id"], tracking_number=booked["tracking_number"])

    def cancel(self, label: Label) -> None:
        self._http.delete(f"/shipments/{label.shipment}").raise_for_status()
