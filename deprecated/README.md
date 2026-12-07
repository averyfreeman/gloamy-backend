# Deprecated integrations

Archived integrations live here outside the Rust module tree, dependency graph, runtime registry, and setup UI. Each archive keeps its former source path and a restoration note.

## MQTT to SOP listener

- **Former path:** `src/channels/mqtt.rs`
- **Archive path:** `deprecated/mqtt-listener/src/channels/mqtt.rs`
- **Status:** dormant source archived; no compiled MQTT listener or broker configuration exists in the current backend.
- **Reason:** no MQTT business feed is currently approved, and the listener was not registered in `src/channels/mod.rs` or started by the daemon. It was not a working shipped integration. The SOP MQTT trigger type and matcher remain parseable for compatibility, but nothing in the current runtime produces MQTT events.
- **Documentation:** the former IoT example is kept at `deprecated/mqtt-listener/docs/sop/cookbook-iot-alert-handler.md`. Active SOP docs now describe only webhook and cron event sources.
- **Restore when:** a named office or financial data feed requires MQTT. Add a typed configuration, daemon lifecycle wiring, authorization and event-size limits, integration tests, OpenAPI setup/status operations, and UI setup before compiling the archived adapter.

The current backend inventory found **zero dedicated smart-home modules** and no smart-home entries in the integration registry. Generic MQTT was archived under the separate deferred-broker decision above.
