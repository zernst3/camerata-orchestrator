FROM node:22-slim
WORKDIR /srv/app
COPY . .
RUN npm ci && npm run build
COPY deploy/api/start.sh /srv/start.sh
ENTRYPOINT ["/srv/start.sh"]
