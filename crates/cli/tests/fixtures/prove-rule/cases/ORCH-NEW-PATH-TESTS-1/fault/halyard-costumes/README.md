# Halyard Street costumes

Hires costumes out to theatre groups. This is the part behind the website: hires, prices and
cancellations, kept in one SQLite file that sits beside the website on the same machine.

- The website signs customers in and writes the table `sessions`.
- The wardrobe enters the costumes with its own program, which writes the table `costumes`.
- Nobody pays online. The till shows what a hire costs and what is owed back, and the shop hands it over.

`DATABASE_FILE=costumes.sqlite npm start` starts it. The machine keeps its log for sixty days.

`npm run check` and `npm test` run on every pull request and before a release.
