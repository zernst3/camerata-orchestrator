# Fennimore Rare Books, shipping room

The packers use it to insure a parcel and to have it picked up.

- `uvicorn shipping.main:app` answers the packers' tablet.
- `python -m shipping.settle` runs every five minutes from a systemd timer on the same server.

The insurer and the courier each have an API that takes a `reference` of ours with an order and finds
the order by it later. Neither of them calls us.
