"""The carriers that take the parcels of the Fell & Finch pottery to its customers."""

import os
import smtplib
from abc import ABC, abstractmethod
from dataclasses import dataclass
from decimal import Decimal
from email.message import EmailMessage

import httpx

TIMEOUT_SECONDS = 20


@dataclass(frozen=True)
class Parcel:
    order_id: int
    recipient: str
    street: str
    postcode: str
    city: str
    weight_grams: int


class Carrier(ABC):
    """Somebody who picks up parcels at the pottery."""

    name: str

    @abstractmethod
    def price(self, parcel: Parcel) -> Decimal:
        """What the carrier charges for this parcel, in euros."""

    @abstractmethod
    def book(self, parcel: Parcel) -> str:
        """Order the pickup and return the carrier's reference. A repeat returns the same one."""

    @abstractmethod
    def close(self) -> None:
        """Give back what the carrier holds open."""

    @abstractmethod
    def label(self, reference: str) -> bytes:
        """The label of a booked parcel as a PDF file for the printer."""


class NordParcel(Carrier):
    """The parcel service for everything up to 31.5 kilograms."""

    name = "nordparcel"

    def __init__(self) -> None:
        self._http = httpx.Client(
            base_url=os.environ["NORDPARCEL_URL"],
            headers={"Authorization": f"Bearer {os.environ['NORDPARCEL_KEY']}"},
            timeout=TIMEOUT_SECONDS,
        )

    def price(self, parcel: Parcel) -> Decimal:
        answer = self._http.get(
            "/v3/prices", params={"postcode": parcel.postcode, "grams": parcel.weight_grams}
        )
        answer.raise_for_status()
        return Decimal(str(answer.json()["eur"]))

    def book(self, parcel: Parcel) -> str:
        answer = self._http.put(
            f"/v3/shipments/fellfinch-{parcel.order_id}",
            json={
                "name": parcel.recipient,
                "street": parcel.street,
                "postcode": parcel.postcode,
                "city": parcel.city,
                "grams": parcel.weight_grams,
            },
        )
        answer.raise_for_status()
        return answer.json()["reference"]

    def label(self, reference: str) -> bytes:
        answer = self._http.get(f"/v3/labels/{reference}.pdf")
        answer.raise_for_status()
        return answer.content

    def close(self) -> None:
        self._http.close()


class BikeMessenger(Carrier):
    """Same day delivery in town. The messenger knows the address from the app."""

    name = "bike"

    def __init__(self) -> None:
        self._http = httpx.Client(
            base_url=os.environ["MESSENGER_URL"],
            headers={"X-Api-Key": os.environ["MESSENGER_KEY"]},
            timeout=TIMEOUT_SECONDS,
        )

    def price(self, parcel: Parcel) -> Decimal:
        return Decimal("7.90") if parcel.weight_grams <= 5_000 else Decimal("11.50")

    def book(self, parcel: Parcel) -> str:
        answer = self._http.put(
            f"/rides/order-{parcel.order_id}",
            json={"to": f"{parcel.recipient}, {parcel.street}, {parcel.postcode} {parcel.city}"},
        )
        answer.raise_for_status()
        return answer.json()["ride"]

    def close(self) -> None:
        self._http.close()

    def label(self, reference: str) -> bytes:
        raise NotImplementedError("the bike messenger has no labels")


class PalletFreight(Carrier):
    """Kilns and whole pallets. The freight office takes orders by email and brings a waybill."""

    name = "freight"

    def __init__(self) -> None:
        self._sender = os.environ["DISPATCH_EMAIL"]
        self._office = os.environ["FREIGHT_OFFICE_EMAIL"]
        self._smtp_host = os.environ["SMTP_HOST"]
        self._smtp_login = (os.environ["SMTP_USER"], os.environ["SMTP_PASSWORD"])

    def close(self) -> None:
        pass

    def price(self, parcel: Parcel) -> Decimal:
        started_100_kg = -(-parcel.weight_grams // 100_000)
        return Decimal("49.00") + started_100_kg * Decimal("18.00")

    def book(self, parcel: Parcel) -> str:
        reference = f"FF-{parcel.order_id}"
        message = EmailMessage()
        message["From"] = self._sender
        message["To"] = self._office
        message["Subject"] = f"Pickup {reference}"
        message.set_content(
            f"One pallet, {parcel.weight_grams / 1000:.0f} kg, to:\n"
            f"{parcel.recipient}\n{parcel.street}\n{parcel.postcode} {parcel.city}\n"
        )
        with smtplib.SMTP(self._smtp_host, 587, timeout=TIMEOUT_SECONDS) as smtp:
            smtp.starttls()
            smtp.login(*self._smtp_login)
            smtp.send_message(message)
        return reference

    def label(self, reference: str) -> bytes:
        raise NotImplementedError("the freight office brings its own waybill")


def carriers() -> dict[str, Carrier]:
    return {c.name: c for c in (NordParcel(), BikeMessenger(), PalletFreight())}
