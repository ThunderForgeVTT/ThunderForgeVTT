#!/usr/bin/env bash
# The server answers the page the worker asks for before it sends a job.
set -euo pipefail
exec 3<>/dev/tcp/127.0.0.1/8080
printf 'GET /sdcpp/v1/capabilities HTTP/1.0\r\nHost: localhost\r\n\r\n' >&3
read -r _ status _ <&3
[[ "$status" == 200 ]]
