FROM node:24-slim AS page
WORKDIR /page
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ ./
RUN npm run build

FROM python:3.13-slim
WORKDIR /srv
COPY requirements.txt ./
RUN pip install --no-cache-dir -r requirements.txt
COPY slipway/ slipway/
COPY --from=page /page/dist web/dist
USER nobody
CMD ["uvicorn", "slipway.app:app", "--host", "0.0.0.0", "--port", "8000", "--proxy-headers"]
