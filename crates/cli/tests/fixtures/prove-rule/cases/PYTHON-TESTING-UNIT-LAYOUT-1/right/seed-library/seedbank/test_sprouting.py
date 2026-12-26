import pytest

from seedbank.lending import expected_sprouting, seeds_to_sow


def test_fresh_seed_sprouts_in_full():
    assert expected_sprouting("bean", harvested=2026, year=2026) == 1


def test_half_of_the_seed_is_left_after_the_half_life():
    assert expected_sprouting("onion", harvested=2024, year=2026) == 0.5


def test_a_crop_without_a_half_life_is_refused():
    with pytest.raises(ValueError, match="quinoa"):
        expected_sprouting("quinoa", harvested=2025, year=2026)


def test_old_seed_is_sown_more_thickly():
    assert seeds_to_sow(20, sprouting=1) == 22
    assert seeds_to_sow(20, sprouting=0.5) == 44


def test_nothing_is_sown_from_dead_seed():
    with pytest.raises(ValueError):
        seeds_to_sow(20, sprouting=0)
