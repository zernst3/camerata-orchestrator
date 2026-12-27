FROM python:3.12-slim
WORKDIR /srv
COPY . .
RUN pip install --no-cache-dir -r requirements.txt && pip install --no-cache-dir --no-deps .
USER nobody
CMD ["uvicorn", "workshop.main:app", "--host", "0.0.0.0", "--port", "8443", "--ssl-certfile", "/run/tls/desk.pem", "--ssl-keyfile", "/run/tls/desk.key", "--timeout-graceful-shutdown", "20"]
