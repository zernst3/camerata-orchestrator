FROM node:22-slim
WORKDIR /srv/app
COPY . .
RUN npm ci && npm run build
CMD ["node", "services/worker/dist/main.js"]
