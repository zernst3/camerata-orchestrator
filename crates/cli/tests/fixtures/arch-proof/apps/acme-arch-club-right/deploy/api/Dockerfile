FROM node:22-trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends imagemagick weasyprint
WORKDIR /srv/app
COPY . .
RUN npm install && npm run build
COPY deploy/api/start.sh /srv/start.sh
ENTRYPOINT ["/srv/start.sh"]
