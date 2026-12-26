import pytest

from loafmath import Formula, loaves_from, scale, water_share

COUNTRY = Formula({"flour": 100, "water": 72, "salt": 2, "starter": 20})
BAGUETTE = Formula({"flour": 100, "water": 68, "salt": 2, "yeast": 0.5})


def test_the_ingredients_add_up_to_the_loaves():
    grams = scale(COUNTRY, loaves=3, loaf_weight=970)

    assert grams == {"flour": 1500, "water": 1080, "salt": 30, "starter": 300}


def test_small_shares_are_rounded_to_whole_grams():
    grams = scale(BAGUETTE, loaves=4, loaf_weight=350)

    assert grams == {"flour": 821, "water": 558, "salt": 16, "yeast": 4}


@pytest.mark.parametrize(("loaves", "loaf_weight"), [(0, 900), (2, 0), (2, -5)])
def test_nothing_is_scaled_to_nothing(loaves, loaf_weight):
    with pytest.raises(ValueError):
        scale(COUNTRY, loaves=loaves, loaf_weight=loaf_weight)


def test_the_water_of_the_starter_counts():
    assert water_share(COUNTRY) == 74.5
    assert water_share(BAGUETTE) == 68.0


def test_a_started_loaf_is_no_loaf():
    assert loaves_from(1500, COUNTRY, loaf_weight=970) == 3
    assert loaves_from(1499, COUNTRY, loaf_weight=970) == 2


@pytest.mark.parametrize("shares", [{"water": 70}, {"flour": 90, "water": 70}])
def test_the_flour_of_a_formula_is_a_hundred(shares):
    with pytest.raises(ValueError, match="flour"):
        Formula(shares)


def test_a_formula_has_no_empty_shares():
    with pytest.raises(ValueError, match="more than 0"):
        Formula({"flour": 100, "water": 0})
