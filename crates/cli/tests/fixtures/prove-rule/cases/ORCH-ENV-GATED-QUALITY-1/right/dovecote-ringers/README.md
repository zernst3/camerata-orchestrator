# Dovecote ringers

The bell ringers of five villages share one page: who rings where on which evening, and whether a tower
has enough ringers yet. Nobody signs in, because the towers put the same list on their doors.

    uv sync
    uv run flask --app dovecote.app run --debug
    uv run pytest

The evenings are kept in `evenings.toml` and change by a commit. The app runs on Fly.
