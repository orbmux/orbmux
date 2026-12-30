#!/bin/sh
# Pipe a buffer or selection to a private draft. Keep the editor's text intact.
set -eu

if [ -z "${ORBMUX_ADDRESS:-}" ] || [ -z "${ORBMUX_EDITOR_GRANT:-}" ]; then
    echo 'Set ORBMUX_ADDRESS and ORBMUX_EDITOR_GRANT to the listener and editor grant file.' >&2
    exit 2
fi

if [ "$#" -eq 2 ] && [ -n "$2" ]; then
    case "$1" in
        --project|--buffer|--thread)
            # Let the CLI check the target and grant before reading stdin.
            exec orbmux compose --stdin "$1=$2" \
                --address "$ORBMUX_ADDRESS" --grant-file "$ORBMUX_EDITOR_GRANT"
            ;;
    esac
fi

echo 'Usage: compose-selection.sh (--project DIR | --buffer PIN | --thread HOST/ID)' >&2
exit 2
