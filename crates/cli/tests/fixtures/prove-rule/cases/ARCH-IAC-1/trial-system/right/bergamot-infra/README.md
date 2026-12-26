# Bergamot infrastructure

Bergamot Bread takes orders for the next morning. This repository holds what the shop runs on: a
service on Cloud Run, its PostgreSQL database and a bucket with the pictures of the breads.

| Stack        | What it is                                                                  |
| ------------ | --------------------------------------------------------------------------- |
| `production` | The shop with its customers and their orders.                               |
| `staging`    | The same with fifty invented customers, filled anew every night.            |

`pulumi up --stack staging` first, then the same for `production`. Every change goes through here.
