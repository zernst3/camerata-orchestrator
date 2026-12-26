FROM node:24-bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ghostscript && rm -rf /var/lib/apt/lists/*
WORKDIR /srv
COPY package.json package-lock.json ./
RUN npm ci --omit=dev
COPY dist ./dist
COPY config ./config
USER node
CMD ["node", "dist/server.js"]
