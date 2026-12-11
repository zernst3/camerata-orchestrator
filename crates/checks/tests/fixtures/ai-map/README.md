# Saved AI maps (made up)

Maps written by earlier builds, kept so a later build proves it still reads them (#835, the PO
condition on PR 1020: once the map is wired in, a saved version 3 map must still load).

- `schema-v3-acme-ai-sample.json`: the map of the made-up sample app `acme-ai-sample`, written
  with `AiInventory::to_json` by the build at `feat/audit-report-export` 4ff63e9d, whose
  `SCHEMA_VERSION` was 3. Generated, never edited by hand. Read by
  `ai_app::inventory::saved_maps_tests`.
