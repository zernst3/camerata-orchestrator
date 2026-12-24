#!/bin/sh
set -e
cd /srv/app
node db/migrate.mjs
node services/api/dist/server.js
