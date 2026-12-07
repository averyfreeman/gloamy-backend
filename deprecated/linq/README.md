# Linq Partner API channel archive

Linq is outside the supported channel list. The adapter, webhook handler, setup wizard and runtime registration are preserved here. The daemon no longer starts the adapter, registers `/linq`, or lists Linq as an active channel. The archived Rust excerpts have no module declarations in the active crate.

Existing `[channels_config.linq]` settings still deserialize. The config API keeps masking Linq credentials and the daemon logs a retirement notice when the table is present. To remove the old config, back up the file and delete the Linq table. Remove the old callback registration at the service separately. Keep the archived settings and token private.

For restoration, use the last active implementation at commit `a1cb749` or recover the adapter and integration excerpts in this directory. Reconnect the runtime, onboarding, proxy selector, and routes, regenerate OpenAPI, and recheck authentication and signature validation before enabling the callback. The retained Meta Cloud and WhatsApp Web adapters are independent of Linq.
