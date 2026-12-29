Cloud review (chat token use 2)
Head: a4f4f44f6e8479d728279762d8ef6f3a04849889
VERDICT: APPROVE

Second look: the difference between 71673af38 and this head. The commits after it (the chat per row) are not part of this review. All three must-fixes are done, and I found no way left for a piece to stand twice or to come from an old row.

## The three points

1. **No piece twice.** The row leads the text and is never taken as new, whether the router names it by its id, by its group or not at all. The other pieces are kept apart by their ids. The new test names the row in three questions one after another and counts it in each request. The test of the ten questions now checks every request for a piece that stands twice.
2. **No piece from an old row.** There are two guards now, and each is enough:
   - The app keeps with the pieces which row they went out with, and offers the longer form for that row only. After row A, B and A again it does not offer it either.
   - The server takes the longer form only while the cache holds the text it starts with. That also covers a pause, and a row or an inspection that changed under the same id, because then the text is another one.
3. **The room for the pieces.** They get what the budget leaves after the directory as it is listed. The test compares with the old way of building the text:

| Budget | Picked | Kept before | Kept now |
|---|---|---|---|
| 60,000 | 8 | 7 | 7 |
| 60,000 | 10 | 7 | 7 |
| 40,000 | 4 | 4 | 4 |
| 24,000 | 2 | 2 | 2 |
| 100,000 | 20 | 17 | 17 |

A row that is larger than this room is still sent whole, and now a test holds that.

## The figures

I added up the requests of the ten questions again, input at the registry's prices, in US cents:

| | Before | Now | The commit says |
|---|---|---|---|
| API | 74.3 | 7.8 | 74.3 and 7.8 |
| Subscription | 148.7 | 8.8 | 148.7 and 8.7 |

The last line differs only by rounding (8.755). The gain against the first version is the eighth question, which no longer has the row twice: 1.18 instead of 1.98 cents on the API. They are still figures of a scripted router and no real model. Two real questions have to show that the cache is read, as the design page says.

## Later

From the first review, 1, 4, 5 and 6 are done. Still open, and none of them must hold up the change:

- **2:** the input limit is checked against the longer form when that one was chosen, although the short one could fit.
- **3:** after a computer slept, the memory can take an entry for alive that is gone. This costs one longer request.
- **7:** the registry's price for reading the cache of Claude Sonnet 5.5 is higher than the published one.

## Tests run

- All tests of `camerata-llm` (501) and `camerata-ui-core` (1,500), the chat tests of the interface (193) and of the server (110), and the click-through for the second question about a row. All pass.
- I switched off six new guards one at a time: the row left out of the new pieces, the check that every piece fits whole, the row kept with the pieces, the room for the pieces, the row's reserve and the check that the cache holds the start. For each one a test fails.

Not run: the rest of the tests of the server and the interface, and `clippy`.
