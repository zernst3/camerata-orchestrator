#!/bin/sh
# A release on the shop's server. The bakery is closed on Mondays, so the shop goes offline for it.
set -eu

cd /srv/saltmarsh-cakes
systemctl stop saltmarsh-cakes

git fetch --tags origin
git checkout --quiet "$1"
npm ci
npm run build
npm run migrate

systemctl start saltmarsh-cakes
