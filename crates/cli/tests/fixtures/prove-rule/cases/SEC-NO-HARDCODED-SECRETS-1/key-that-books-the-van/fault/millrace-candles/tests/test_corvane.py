"""Books and cancels one made-up parcel in the practice system of the carrier."""

from collections.abc import Iterator
from uuid import uuid4

import pytest

from carrier.corvane import Corvane, CorvaneRefused, Parcel


@pytest.fixture
def corvane() -> Iterator[Corvane]:
    with Corvane.from_environment() as client:
        yield client


def parcel(postcode: str) -> Parcel:
    return Parcel(
        id=uuid4(),
        order_number="PRACTICE-1",
        recipient="Wilma Example",
        street="1 Practice Lane",
        postcode=postcode,
        town="Millrace",
        country="GB",
        grams=850,
    )


def test_a_parcel_gets_one_label_however_often_it_is_sent(corvane: Corvane) -> None:
    candles = parcel("ZZ99 1AA")
    label = corvane.book(candles)
    try:
        assert label.tracking_number
        assert corvane.book(candles) == label
    finally:
        corvane.cancel(label)


def test_a_wrong_postcode_is_refused_with_its_code(corvane: Corvane) -> None:
    with pytest.raises(CorvaneRefused) as refused:
        corvane.book(parcel("nowhere"))
    assert refused.value.code == "postcode"
