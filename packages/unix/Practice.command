#!/usr/bin/env bash
# Starts a practice network on this computer only, with coins to play with. It
# forgets everything when it stops.
exec "$(dirname "$0")/Yin.command" --dev "$@"
