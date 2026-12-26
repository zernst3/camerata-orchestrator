# Rivet & Loan

The desk program of the tool library: members, tools and what is out on loan.

    dbmate --migrations-dir db/migrations up
    gunicorn library.main:app

The database is built from the files in `db/migrations`. Production runs `dbmate up` before each
release.
