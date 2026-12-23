FROM node:22-trixie-slim
WORKDIR /srv/app
COPY . .
RUN npm install && npm run build
CMD ["node", "services/worker/dist/main.js"]
