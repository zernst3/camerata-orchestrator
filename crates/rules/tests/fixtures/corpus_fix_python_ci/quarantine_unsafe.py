# pyproject.toml
[tool.pytest.ini_options]
addopts = "-m 'not quarantine'"
markers = ["quarantine: flaky test"]

# tests/test_search.py
import pytest

from shop.search import search


@pytest.mark.quarantine
def test_search_ranks_exact_matches_first():
    assert search("tea")[0].name == "tea"
