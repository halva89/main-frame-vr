#!/usr/bin/env bash
set -euo pipefail

repo_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
monado_dir=${MONADO_PHONE_DIR:-"$HOME/Downloads/main-frame-vr-phone-test/monado-phone-v3"}
manifest="$monado_dir/openxr_monado-local.json"

if [[ ! -f "$monado_dir/libopenxr_monado.so" || ! -x "$monado_dir/monado-service" ]]; then
    echo "Monado Phone binaries not found in $monado_dir" >&2
    exit 1
fi

python3 - "$monado_dir" "$manifest" <<'PY'
import json
import pathlib
import sys

directory = pathlib.Path(sys.argv[1]).resolve()
manifest = pathlib.Path(sys.argv[2])
manifest.write_text(json.dumps({
    "file_format_version": "1.0.0",
    "runtime": {"name": "Monado", "library_path": str(directory / "libopenxr_monado.so")},
}, indent=2) + "\n")
PY

case ${1:-} in
    service)
        # A local copy of Arch's gst-plugin-va also works when installing a
        # system package is unavailable. The phone stream needs vah265enc.
        local_va_plugin=${XDG_CACHE_HOME:-"$HOME/.cache"}/main-frame-vr/gst-va/usr/lib/gstreamer-1.0
        if [[ -f "$local_va_plugin/libgstva.so" ]]; then
            export GST_PLUGIN_PATH="$local_va_plugin${GST_PLUGIN_PATH:+:$GST_PLUGIN_PATH}"
        fi
        if ! gst-inspect-1.0 vah265enc >/dev/null 2>&1; then
            echo "Missing GStreamer vah265enc; install gst-plugin-va (Arch: sudo pacman -S gst-plugin-va)" >&2
            exit 1
        fi
        interface=${MONADO_NET_IFACE:-wlan0}
        lan_ip=$(ip -4 -o addr show dev "$interface" | awk 'NR == 1 { split($4, a, "/"); print a[1] }')
        if [[ -z "$lan_ip" ]]; then
            echo "No IPv4 address on $interface" >&2
            exit 1
        fi
        cache_dir=${XDG_CACHE_HOME:-"$HOME/.cache"}/main-frame-vr
        mkdir -p "$cache_dir"
        helper="$cache_dir/monado-multicast-interface.so"
        cc -Wall -Wextra -shared -fPIC -o "$helper" "$repo_dir/scripts/monado-multicast-interface.c" -ldl
        export MONADO_MULTICAST_INTERFACE="$lan_ip"
        export LD_PRELOAD="$helper${LD_PRELOAD:+:$LD_PRELOAD}"
        export XRT_COMPOSITOR_FORCE_XCB=1
        exec "$monado_dir/monado-service"
        ;;
    probe)
        cd "$repo_dir"
        XR_RUNTIME_JSON="$manifest" cargo run -- --xr-info
        ;;
    *)
        echo "Usage: $0 {service|probe}" >&2
        exit 2
        ;;
esac
