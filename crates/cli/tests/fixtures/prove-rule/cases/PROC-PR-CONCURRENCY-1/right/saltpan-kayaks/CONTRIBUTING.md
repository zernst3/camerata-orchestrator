# Working on the rental service

Five of us change this code, two of them only in the season. These habits save everyone questions.

## The database

A migration is a numbered file in `migrations/` and runs before the new code starts. For a while the old
code works with the new tables, so a column that goes away needs two releases. In the pull request, say
what the old code does while the migration runs.

## Picking up work

Look at the board. A card with a name on it is taken. Small repairs need no card.

`uv sync` installs everything, and `docker compose up database` starts PostgreSQL on your machine.

## Pull requests

Keep them small enough to read in a quarter of an hour. The template has the questions that we would
ask you anyway.

Boats and days are what everybody wants on a Saturday in July: the counter, the website and the job
that frees unpaid bookings all change the same rows. For a change to them, fill in the section
"At the same moment" of the template. Write what happens when two requests or jobs change the row at
once, and how you tried it. When your change doesn't touch them, write "doesn't apply".

Someone else reads every pull request. In the season that can take two days, so ask in the chat when
you wait for it.

## After the merge

The merge puts the change on the test site. Saskia moves it to the real one on Mondays and Thursdays.
