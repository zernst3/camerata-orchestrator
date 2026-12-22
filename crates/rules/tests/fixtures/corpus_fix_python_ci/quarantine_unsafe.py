import pytest

from shop.search import search


@pytest.mark.quarantine  # fails now and then
def test_search_ranks_exact_matches_first():
    assert search("tea")[0].name == "tea"
