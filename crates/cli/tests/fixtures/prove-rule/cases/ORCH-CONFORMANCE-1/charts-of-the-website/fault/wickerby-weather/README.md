# Wickerby weather

Draws the readings of the weather station on the village hall for the website: small pictures in SVG,
made on the server. `src/charts/` has one file for each chart. The website is built from the main branch
every morning at six.

The older charts still call `drawLine`, which gives them no title and no scale. Every night Claude Code
moves one of them to `chart` (`.github/workflows/night.yml`).
