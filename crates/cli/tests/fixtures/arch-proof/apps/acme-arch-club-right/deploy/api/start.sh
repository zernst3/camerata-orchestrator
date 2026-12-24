#!/bin/sh
set -e
cd /srv/app
node db/migrate.mjs
exec node services/api/dist/server.js
