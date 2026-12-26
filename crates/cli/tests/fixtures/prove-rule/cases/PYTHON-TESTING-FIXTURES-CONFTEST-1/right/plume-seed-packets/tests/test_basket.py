import json

import pytest
from seedshop.basket import Basket, Line, NotShippedThere, Seeds, delivery_days, packing_list
from seedshop.config import ShopConfig, config

RADISH = Seeds("Radish 'Flamboyant'", 250)
KALE = Seeds("Kale 'Nero'", 320)
SWEET_PEA = Seeds("Sweet pea 'Matucana'", 410)


def basket_with(*lines: tuple[Seeds, int]) -> Basket:
    basket = Basket()
    for seeds, packets in lines:
        basket.add(seeds, packets)
    return basket


def test_the_same_seeds_share_a_line():
    basket = basket_with((RADISH, 1), (KALE, 2), (RADISH, 3))
    assert basket.lines == [Line(RADISH, 4), Line(KALE, 2)]


def test_an_empty_basket_costs_nothing():
    assert Basket().total_cents == 0


def test_no_packets_are_refused():
    with pytest.raises(ValueError, match="at least one"):
        Basket().add(KALE, 0)


def test_a_few_packets_travel_as_a_letter():
    assert basket_with((RADISH, 2), (KALE, 1)).total_cents == 820 + 240


def test_more_packets_need_a_parcel():
    basket = basket_with((RADISH, 13))
    assert basket.goods_cents == 3250
    assert basket.postage_cents == 590


def test_postage_is_free_from_the_limit_on():
    assert basket_with((KALE, 11)).postage_cents == 0


def test_the_office_can_lower_the_limit_for_free_postage(monkeypatch):
    monkeypatch.setattr(config, "free_postage_from_cents", 1500)
    assert basket_with((SWEET_PEA, 4)).postage_cents == 0
    assert basket_with((SWEET_PEA, 3)).postage_cents == 240


def test_a_large_order_gets_a_gift():
    assert basket_with((RADISH, 12), (KALE, 8)).has_gift
    assert not basket_with((RADISH, 12), (KALE, 7)).has_gift


def test_the_packing_list_names_every_line():
    text = packing_list([Line(RADISH, 2), Line(SWEET_PEA, 10)])
    assert text == "  2 x Radish 'Flamboyant'\n 10 x Sweet pea 'Matucana'"


def test_letters_to_austria_take_four_days():
    assert delivery_days("AT") == 4


def test_the_christmas_post_is_slower(christmas_post):
    assert delivery_days("AT") == 7


def test_seeds_stay_in_the_countries_we_ship_to():
    with pytest.raises(NotShippedThere):
        delivery_days("AU")


def test_the_file_of_the_office_changes_only_what_it_names(tmp_path):
    path = tmp_path / "shop.json"
    path.write_text(json.dumps({"letter_cents": 260, "colour": "green"}), encoding="utf-8")
    loaded = ShopConfig()
    loaded.load(path)
    assert loaded == ShopConfig(letter_cents=260)
