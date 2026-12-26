FROM python:3.13-slim
COPY --from=ghcr.io/astral-sh/uv:0.14.0 /uv /bin/uv
WORKDIR /srv
COPY pyproject.toml ./
RUN uv sync --no-dev
COPY dovecote ./dovecote
COPY evenings.toml ./
USER nobody
CMD ["/srv/.venv/bin/gunicorn", "--bind", "0.0.0.0:8080", "--workers", "2", "dovecote.app:app"]
