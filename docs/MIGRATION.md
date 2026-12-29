# Compatibility decision — superseded migration plan
28.12.2026: user explicitly removed the requirement to load saves from the previous engine (Python 1.x).
- Engine 2.0 starts fresh worlds. No mandatory legacy save importer, converter, schema parity, preservation of old runtime IDs or dual-write.
- Keep old releases/saves untouched and readable by their own old engine. Prior project and functional roadmap remain design sources, not a save-compatibility contract.
- LegacyOrigin is optional provenance metadata, not importer implementation.
- New engine must still have its own versioned save schema, durable event queue, crash recovery and deterministic replay (R00+.7). Define own upgrade rules from its first actual save release.
- Asset conservation, causal chronology, deterministic output at different worker counts and meaningful domain tests remain mandatory. Compare old/new performance and behavior when useful, not require matching old random histories.
- Any future legacy importer is a new optional feature only upon explicit request; never invent missing records or modify original saves.
Earlier migration details remain in v0.4.0 and older archives as historical design, not current requirements.
