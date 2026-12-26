FROM python:3.14-slim
RUN apt-get update && apt-get install -y --no-install-recommends ffmpeg && rm -rf /var/lib/apt/lists/*
WORKDIR /srv/attic-voices
COPY requirements.txt .
RUN pip install --no-cache-dir -r requirements.txt
COPY archive archive
USER nobody
CMD ["uvicorn", "archive.main:app", "--host", "0.0.0.0", "--port", "8000"]
