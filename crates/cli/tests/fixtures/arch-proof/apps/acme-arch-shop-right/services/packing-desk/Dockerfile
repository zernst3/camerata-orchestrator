FROM node:22-slim AS pantry
WORKDIR /app
# The packing room gets what we tried there, the lock file sees to that.
COPY package.json package-lock.json /app/
RUN npm ci --omit=dev

FROM node:22-slim
WORKDIR /app
COPY package.json ./
COPY --from=pantry /app/node_modules ./node_modules
COPY dist ./dist
USER node
EXPOSE 8080
CMD ["node", "dist/server.js"]
