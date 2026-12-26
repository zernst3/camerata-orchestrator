# Plumbline platform

The AWS side of Plumbline, the public height map of the coast. Volunteers upload drone pictures of
beaches, a worker on our own machines turns them into height maps, and everyone can see on the website
how much sand a storm has taken.

| Folder            | What it is                                                                       |
| ----------------- | -------------------------------------------------------------------------------- |
| `live/production` | What the volunteers use. Applied by the workflow on every merge to `main`, and by the two people on call from their laptops when something can't wait. |
| `live/sandbox`    | Karin's playground for new drone formats. Only Karin applies it.                  |
| `modules/uploads` | The bucket and the queue, used by both.                                          |
| `bootstrap`       | The bucket for the state. Applied once in March 2026.                            |
