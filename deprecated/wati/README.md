# WATI channel archive

WATI is a separate former WhatsApp provider. The daemon retains its direct Meta Cloud and WhatsApp Web adapters. It no longer starts WATI, serves its verification or message callbacks at `/wati`, or reports WATI in the channel list. The adapter and prior setup documentation are preserved in this archive.

Existing `[channels_config.wati]` settings still deserialize and the config API masks their credentials. The daemon logs a retirement notice. Back up the config before removing the old table, then remove the callback registration at the service separately.

Commit `a1cb749` contains the last active code. Restoration requires the adapter, startup and webhook registration, channel status and generated contract.
