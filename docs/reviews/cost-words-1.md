Cloud review (cost words)
Head: 5a7af4602c135e5c465492b7cc132a6f812ead89
VERDICT: CHANGES

Reviewed: the commit 1699fcfe4 on c94dd6344, and the section "The words beside the figure" of the design page. The conversation pieces that are on the same branch were not part of it.

No figure changes, and the words follow the calls that a run really made: also after a resume, after a changed setting and with several stages. One new sentence promises more than the app can know.

## Must fix

**"It ran on a Claude Code subscription, so nobody is billed this amount."** The app knows that the calls went through the `claude` program. It doesn't know how that program is signed in or what is paid for it. In these ordinary cases somebody does pay:

1. **`claude` is signed in with a Console account.** That is one of the choices at its login, and it bills by the token. The app only takes the variable `ANTHROPIC_API_KEY` away before it starts the program. A key that the Console login saved, an `apiKeyHelper`, `ANTHROPIC_AUTH_TOKEN` and the variables for a cloud provider all stay and come before the subscription.
2. **The subscription is over its limit and usage credits are on.** The run then goes on and is paid for in money.

Both are in the program's own documentation (code.claude.com/docs/en/authentication, "Authentication precedence", and code.claude.com/docs/en/costs, "Add usage credits to your subscription").

Input: any finished run whose calls have the backend `cli`, on a machine with one of the two. The screen shows the amount and says that nobody pays it. The old words were wrong for a normal subscription, but they erred to the safe side. These tell a person not to look at a bill that does come.

Places:
- `crates/ui-core/src/scan/actual_cost.rs`, `actual_cost_note`: the sentence for `Subscription`, and "The part that ran on a Claude Code subscription is not billed" for `PartlySubscription`.
- The same promise in `docs/USER_GUIDE.md`, "Actual cost".

A way out that is true in every case, for example: "It ran through Claude Code. A subscription covers this within its limits; with an API login or usage credits it can be billed." For the mixed run the same about "the part that ran through Claude Code". No new data is needed.

## What holds

- **The backend is read from the calls.** Every way a call is counted (a stage, a call without an answer, a stored reply of a resumed run, the rechecked clone judge, the group review and the rule fit judge after the finder) writes the model with the mark and the mode together with the cost. I found none that adds a cost and leaves them out.
- **A run without that record** (an older build) is called neither billed nor not billed.
- **The line in the box** ("On the CLI backend the run can cost more than this figure ...") stands for both finders on the CLI backend and never on the API.
- **The figure is the same everywhere.** The box, the pre-flight, the command line, the saved offer and a resume are now compared for the engine finder as well, on both backends and as a batch. A price raised by 10 percent in the pre-flight alone, which no test noticed in the last review, now makes `every_place_shows_one_figure_for_a_run_of_the_engine_finder` fail.
- **Guards switched off, one at a time:** 10 in the new code, and for each a test fails: the mark of the CLI calls, the batch, calls without a record, the mixed run, the price of a cache write, the run without an amount, the line in the box (three switches) and the cache count that the screen passes on.

**Tests run on this head:**
- All 1,509 tests of `camerata-ui-core`, and `cargo fmt --check`.
- The 663 tests of the inspection screens. 18 about picking folders and about exports fail in this container as root and pass without root's rights.
- 353 server tests: the stage figures, the model record, the pre-flight, the meter and the recheck. All pass.
- Not run: the rest of the server, the command line, the click-throughs, `clippy`, a real run.

## Later

1. **"1.25x" is wrong with `CAMERATA_ANTHROPIC_CACHE_TTL_1H` switched on.** A real-time API run then keeps its cache for an hour and pays twice the price. The amount counts that rightly (`PriceBasis`), but the words say 1.25x. The design page says that 1.25x "stands only where every write had that price". The switch is in no guide, so this is small. "1.25x, or 2x when kept for an hour" would be true for all runs.
2. The two points that the design page leaves open (the help topic about the clone judge, "0.1x" for a model with its own price) are right as described.
