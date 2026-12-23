FROM python:3.12-slim
WORKDIR /srv
COPY . .
RUN pip install --no-cache-dir .
USER nobody
CMD ["uvicorn", "workshop.main:app", "--host", "0.0.0.0", "--port", "8000"]
