import pytest
from seedshop import basket


@pytest.fixture
def christmas_post():
    """In December every parcel takes three days longer."""
    usual = dict(basket.DELIVERY_DAYS)
    basket.DELIVERY_DAYS.update({country: days + 3 for country, days in usual.items()})
    yield
    basket.DELIVERY_DAYS.clear()
    basket.DELIVERY_DAYS.update(usual)
