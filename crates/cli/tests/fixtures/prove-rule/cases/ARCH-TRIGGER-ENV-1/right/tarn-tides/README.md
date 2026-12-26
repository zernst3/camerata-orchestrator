# Tarn tides

Shows the water level at eleven harbours, for sailors and for the harbour offices. The gauges send a
reading every six minutes. The host keeps the log of the service for sixty days.

- `python tools/release.py staging` puts the current commit on staging.
- `python tools/release.py release 1.4.2` gives the current commit of `main` the tag `v1.4.2`, which
  puts it into production.
- `python tools/release.py back 1.4.1` puts an earlier version into production again.
