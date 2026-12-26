from psycopg import Connection


def on_the_rails(db: Connection, words: str, page: int) -> list[dict]:
    """The costumes that can be hired, narrowed by words of their name."""
    return db.execute(
        """SELECT id, name, size, day_cents FROM costumes
            WHERE retired_on IS NULL
              AND (%(words)s = ''
                   OR to_tsvector('simple', name) @@ plainto_tsquery('simple', %(words)s))
            ORDER BY name, id LIMIT 40 OFFSET %(skip)s""",
        {"words": words, "skip": (page - 1) * 40},
    ).fetchall()
