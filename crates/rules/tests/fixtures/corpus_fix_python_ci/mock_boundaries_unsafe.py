# shop/rates.py
from httpx import get


def in_euro(amount):
    reply = get("https://rates.example.com/usd", timeout=5)
    return amount * reply.json()["rate"]


# tests/test_rates.py
from unittest.mock import create_autospec

import httpx

from shop.rates import in_euro


def test_in_euro(monkeypatch):
    fake = create_autospec(httpx.get, return_value=httpx.Response(200, json={"rate": 2}))
    monkeypatch.setattr("httpx.get", fake)
    assert in_euro(10) == 20
