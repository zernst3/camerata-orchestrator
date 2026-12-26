"""The two companies the shipping room orders from. Both speak the same kind of API."""

import os
from dataclasses import dataclass

import httpx

REFUSED = {400, 404, 422}


@dataclass(frozen=True)
class Service:
    address: str
    key: str
    orders: str

    def _headers(self) -> dict[str, str]:
        return {"Authorization": f"Bearer {self.key}", "Accept": "application/json"}

    def order(self, body: dict[str, str | int]) -> tuple[str, str | None]:
        """`done` with their number, `failed` when they refused, `pending` when nobody can say.

        An order that comes twice with one reference is one order for them.
        """
        try:
            answer = httpx.post(
                self.address + self.orders, json=body, headers=self._headers(), timeout=10
            )
        except httpx.HTTPError:
            return "pending", None
        if answer.is_success:
            return "done", answer.json()["number"]
        return ("failed" if answer.status_code in REFUSED else "pending"), None

    def find(self, reference: str) -> str | None:
        """Their number of the order with this reference of ours."""
        answer = httpx.get(
            self.address + self.orders,
            params={"reference": reference},
            headers=self._headers(),
            timeout=10,
        )
        answer.raise_for_status()
        found = answer.json()["orders"]
        return found[0]["number"] if found else None


INSURER = Service(os.environ["INSURER_URL"], os.environ["INSURER_KEY"], "/v1/policies")
COURIER = Service(os.environ["COURIER_URL"], os.environ["COURIER_KEY"], "/v2/pickups")
