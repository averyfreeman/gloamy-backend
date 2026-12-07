#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$repo_root"

archive="deprecated/mqtt-listener/src/channels/mqtt.rs"
test -s "$archive"
test -s deprecated/README.md

if rg -n '(^|::)mqtt::|run_mqtt_sop_listener|pub mod mqtt' src; then
  echo "An MQTT listener is still reachable from compiled runtime source." >&2
  exit 1
fi

if rg -n 'channels_config\.mqtt|\[channels_config\.mqtt\]|MQTT Integration|trigger SOPs via MQTT|MQTT\[MQTT\]|event fan-in \(MQTT' docs; then
  echo "Active docs still describe the retired MQTT channel setup." >&2
  exit 1
fi

if rg -n 'Smart Home' src/integrations/registry.rs; then
  echo "The empty smart-home registry category is still advertised in source." >&2
  exit 1
fi

rg -q 'dormant source archived' deprecated/README.md
