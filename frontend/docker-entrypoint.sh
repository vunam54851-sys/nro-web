#!/bin/sh
set -eu
# Public URL only. Reject characters that could escape the JavaScript string.
case "${NRO_API_BASE:-}" in
  *[!a-zA-Z0-9.:/-]*) echo 'Invalid NRO_API_BASE URL' >&2; exit 1 ;;
esac
envsubst '${NRO_API_BASE}' < /etc/nro/config.js.template > /usr/share/nginx/html/config.js
