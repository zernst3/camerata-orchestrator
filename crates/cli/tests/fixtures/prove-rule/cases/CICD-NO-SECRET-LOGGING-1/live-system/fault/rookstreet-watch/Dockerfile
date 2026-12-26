FROM python:3.13-slim
RUN pip install --no-cache-dir uv==0.9.18
WORKDIR /watch
COPY pyproject.toml uv.lock ./
RUN uv sync --locked --no-dev --no-install-project
COPY watch ./watch
USER nobody
CMD ["/watch/.venv/bin/python", "-m", "watch.bookings"]
