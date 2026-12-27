# Database libraries of JavaScript apps (#1735)

An app that keeps its data through a JavaScript or TypeScript database library is asked the
database rules, with no SQL file needed. This page holds what the detection rests on: the packages
and where each was checked, the decisions, and what is still open. How the code works is in
`docs/TECHNICAL.md`, "JavaScript database libraries".

## The packages

Every name was read in the npm registry on 2026-12-26, at `https://registry.npmjs.org/<package>`,
and on the publisher's own page below on the same day. The version is the `latest` tag of that day.

| Label | Packages | Version | Publisher's page |
|---|---|---|---|
| Prisma | `@prisma/client` | 7.10.1 | https://www.prisma.io/docs/orm/prisma-client/setup-and-configuration/introduction |
| Prisma | `@prisma/orm-postgres` | 8.0.1 | https://www.prisma.io/docs/orm |
| Prisma | `@prisma/orm-mysql`, `@prisma/orm-mariadb`, `@prisma/orm-sqlite` | 8.0.1-ea.0 (Early Access) | https://www.prisma.io/docs/orm |
| Prisma | `@prisma/orm-target-postgres` | 8.0.1 | README of `@prisma/orm-postgres` |
| Prisma | `@prisma/orm-target-mysql`, `-mariadb`, `-sqlite` | 8.0.1-ea.0 | npm registry |
| Prisma on MongoDB | `@prisma/orm-mongo`, `@prisma/orm-target-mongo` | 8.0.1-ea.0 | npm registry |
| Drizzle | `drizzle-orm` | 0.45.4 | https://orm.drizzle.team/docs/get-started-postgresql |
| TypeORM | `typeorm` | 1.1.4 | the package itself (its site couldn't be opened) |
| Sequelize | `sequelize` | 6.37.8 | https://github.com/sequelize/website, `versioned_docs/version-6.x.x/getting-started.md` |
| Sequelize | `@sequelize/core` | 7.0.0-alpha.48 | https://github.com/sequelize/website, `docs/getting-started.mdx` |
| Knex | `knex` | 3.3.0 | https://github.com/knex/documentation, `src/guide/index.md` |
| Kysely | `kysely` | 0.29.10 | npm registry only |
| MikroORM | `@mikro-orm/postgresql`, `pglite`, `mysql`, `mariadb`, `sqlite`, `libsql`, `sql-js`, `mssql`, `oracledb` | 7.2.16 | https://github.com/mikro-orm/mikro-orm, `docs/docs/quick-start.md` |
| MikroORM | `@mikro-orm/better-sqlite` (up to version 6) | 6.6.14 | npm registry |
| MikroORM on MongoDB | `@mikro-orm/mongodb` | 7.2.16 | https://github.com/mikro-orm/mikro-orm, `docs/docs/quick-start.md` |
| Mongoose | `mongoose` | 9.13.6 | https://github.com/Automattic/mongoose |
| MongoDB driver | `mongodb` | 8.0.0 | https://github.com/mongodb/node-mongodb-native |
| Firestore | `@google-cloud/firestore` | 9.4.1 | https://docs.cloud.google.com/nodejs/docs/reference/firestore/latest |
| Firestore | `firebase/firestore`, `firebase/compat/firestore` (imports) | 13.5.1 | https://firebase.google.com/docs/firestore/quickstart |
| Firestore | `firebase-admin/firestore` (import) | 14.7.0 | https://firebase.google.com/docs/firestore/quickstart |
| Firestore | `@react-native-firebase/firestore` | 27.2.0 | https://github.com/invertase/react-native-firebase |
| Firestore | `@angular/fire/firestore`, `@angular/fire/compat/firestore` (imports) | 22.0.0 | npm registry |
| node-postgres | `pg` | 8.23.1 | https://github.com/brianc/node-postgres |
| Postgres.js | `postgres` | 4.4.0 | https://github.com/porsager/postgres |
| mysql | `mysql` | 2.18.1 | https://github.com/mysqljs/mysql |
| mysql2 | `mysql2` | 3.27.0 | https://github.com/sidorares/node-mysql2 |
| better-sqlite3 | `better-sqlite3` | 13.2.0 | https://github.com/WiseLibs/better-sqlite3 |
| Neo4j driver (no rules yet) | `neo4j-driver` | 6.3.2 | https://github.com/neo4j/neo4j-javascript-driver |

## What was checked about the libraries

All read on 2026-12-26.

| Claim | Where |
|---|---|
| Prisma 8 has no `@prisma/client`. Each database has a package of its own. | https://www.prisma.io/docs/orm |
| A schema of Prisma 8 has no `datasource` block. The database is chosen in `prisma.config.ts`. A project that moved from version 7 may keep its old schema with the block. | https://www.prisma.io/docs/orm/coming-from-prisma-orm-7 |
| A starter schema of Prisma 8 begins with `// use prisma-8` and holds models. An app that puts Prisma together itself lists the target package and not `@prisma/orm-postgres`. | README of `@prisma/orm-postgres` 8.0.1 |
| Prisma 7 names the database in a `datasource` block, may split a schema over several files and generates its client into the app. | https://www.prisma.io/docs/orm/prisma-schema/overview/data-sources and https://www.prisma.io/docs/orm/prisma-schema/overview/location |
| A plain `DateTime` is `timestamp(3)` up to Prisma 7 and `timestamptz(3)` from Prisma 8 on. | https://www.prisma.io/docs/orm/core-concepts/supported-databases/postgresql and https://www.prisma.io/docs/orm/coming-from-prisma-orm-7 |
| Drizzle has `real` and `doublePrecision`. Its `timestamp` has no zone by default, and `mode: 'string'` converts nothing. | https://orm.drizzle.team/docs/column-types/pg |
| Drizzle's tables for MySQL and SQLite come from `drizzle-orm/mysql-core` and `drizzle-orm/sqlite-core`. | https://orm.drizzle.team/docs/column-types/mysql and https://orm.drizzle.team/docs/column-types/sqlite |
| Mongoose has a type `Double`. | https://github.com/Automattic/mongoose, `docs/schematypes.md` |
| Firestore keeps a number with a fraction as a floating-point number of 64 bits. | https://firebase.google.com/docs/firestore/manage-data/data-types |
| `float` in TypeORM and `FLOAT` in Sequelize are column types. | the type files in the packages |

**Not checked.** The pages of MySQL and SQLite couldn't be opened from the place where this was
written. So these stand on the rule texts and on the product owner's ruling alone: MySQL keeps a
`TIMESTAMP` in UTC and converts no `DATETIME`, SQLite has no type for dates, MySQL has no partial
index and SQLite has them.

## Decisions

1. **Which database a schema names decides, for the whole repository.** A schema on MongoDB brings
   the rules without tables, also when the package file names `@prisma/client`. A schema with
   tables beside it brings both groups. Models without a `datasource` belong to a schema that has
   one elsewhere, or to Prisma 8, where the package names the database. With neither in sight they
   count as tables, the more common case.
2. **The `prisma` package alone brings nothing.** Since version 8 it is the command line of a whole
   platform, and an app that uses the database also has a schema or a package from the table.
3. **Three rules reach databases without tables**, as the product owner ruled on 2026-12-22: exact
   values, one query for each item and the record of privileged changes. The first two reached every
   app with an API already. Each joins the group `document-db` through `extra_domains`. No rule
   text, default, kind or severity changed.
4. **Firestore is found by its own part, not by the `firebase` package.** That package also stands
   for sign-in and file storage.
5. **The line for a project saved before stays neutral.** Nothing saved says what a project was
   offered. An operator who took out every one of the rules reads the same line as one who never
   saw them, so it says that the rules are not part of this inspection and not that they are new.
   Someone who kept one of them reads nothing. MongoDB and Firestore apps with an API bring only
   one rule that they didn't have before, so there the line comes back when that rule is taken out.
6. **Everything in a test folder is left out**, also a package file and a schema.
7. **TypeORM counts as tables**, although it has a driver for MongoDB. An app with TypeORM on
   MongoDB lists `mongodb` too and gets both groups.

## What proves it

The tests are in `crates/server/src/onboard/propose/`, in `db_library_tests.rs` and
`db_library_inspection_tests.rs`. Each of these points was taken out once to see its test fail.

| Point | Test that fails without it |
|---|---|
| Prisma 8, `mysql` and `@sequelize/core` are seen | `each_library_in_the_package_file_brings_its_rules`, `a_schema_of_prisma_8_sets_the_label_of_its_package` |
| A package file and a schema in a test folder bring nothing | `a_library_that_is_only_named_brings_nothing`, `an_app_that_only_names_a_library_is_asked_no_database_rule` |
| No line for a project that left one rule out | `a_saved_project_without_the_new_rules_gets_a_line_and_one_that_left_a_rule_out_none` |
| Correct tables on MySQL and SQLite: the rules say why they are correct | `correct_tables_on_mysql_and_sqlite_have_no_finding_and_the_rules_say_why` |
| An inspection reads `.prisma` files | `a_prisma_app_is_asked_the_database_rules_and_its_float_price_is_a_finding`, `a_secret_in_a_prisma_schema_is_found` and four more |

The reviewer in these tests is scripted. They show that the right rules and the whole schema reach
it and that its finding stays. How well a real model judges a schema is not proven.

## Open questions

1. **One line for the app about dates without a zone.** The product owner asked for it on
   2026-12-22: "Dates are stored without a zone. That works while only this app reads them. ..."
   `SQL-TIMESTAMPTZ-1` now says that such a column is no fault while only the library uses it. It
   doesn't ask for that line. The same holds for the one line about `DATETIME` in MySQL.
2. **Generated migrations.** The rule speaks of "a column that a data library creates". It doesn't
   name the folders that Prisma and Drizzle write (`migration_lock.toml`, `meta/_journal.json`), so
   a reviewer has to know that this SQL is the library's.
3. **Partial indexes in SQLite.** `SQL-SOFT-DELETE-PARTIAL-INDEX-1` names a generated column as the
   way in a database without partial indexes, with MySQL as its example. It doesn't say that SQLite
   has them.
4. **Copies of a schema.** Prisma 8 keeps a copy of the schema with each migration, and Prisma 7 may
   write one beside its generated client. A copy that is checked in is now read, counted and billed
   like the original. Should copies be left out as generated files?
5. **Libraries not seen yet:** `sqlite3`, `mariadb`, `mssql`, `oracledb`, the drivers of Neon,
   Vercel, PlanetScale and libSQL, and DynamoDB. An app that uses one of them without a library
   from the table gets no database rule and no line about it. They belong to the issue on the other
   languages (#1747).
6. **Two ways of loading a package are not seen:** `import pg = require('pg')` and an address such
   as `https://deno.land/x/postgres`. The second is common in Supabase functions, which get the
   rules anyway.
7. **Five rules about Supabase belong to the database rules**, for every language: four about
   functions in the database and one about access rules for rows. An app on MySQL or SQLite is asked
   them too and answers "not applicable". Should they wait for PostgreSQL?
8. **An optional peer dependency counts as used.** That concerns adapters more than apps.
