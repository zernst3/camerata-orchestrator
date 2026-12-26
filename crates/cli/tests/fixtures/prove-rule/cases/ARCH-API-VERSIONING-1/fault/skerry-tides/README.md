# Skerry Tides

Tide times, water levels and crossing windows for the causeways of the northern islands.

Harbour offices, ferry lines and two weather apps read this API with a key of their own. Their
programs are not part of this repository.

```
uvicorn skerry.api:app --host 0.0.0.0 --port 8000
```

`DATABASE_URL` and `GAUGE_SECRET` come from the settings of the host.
