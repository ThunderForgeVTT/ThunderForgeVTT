#!/bin/sh
# Become the server.
#
# The server brings the schema up to date itself before it binds (spec 109:
# the migrations are embedded in the binary, and a database Diesel migrated is
# baselined first), so there is nothing to run here. Migrations stay in the
# one app container rather than a sidecar: there is no second writer to race.
# If the schema cannot be applied the server exits non-zero and the instance
# does not start — a server answering requests against a half-migrated
# database is worse than a server that is plainly down.
set -eu

echo "thunderforge: starting server on 0.0.0.0:30000"
exec /usr/local/bin/thunderforge \
  --ip-address 0.0.0.0 \
  --port 30000 \
  --data-path "${THUNDERFORGE_DATA_PATH:-/srv/thunderforge/data}"
