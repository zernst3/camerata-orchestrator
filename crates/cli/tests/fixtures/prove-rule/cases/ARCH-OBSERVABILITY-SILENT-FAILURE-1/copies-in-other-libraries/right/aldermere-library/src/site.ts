import { createHash } from "node:crypto";

import { serve } from "@hono/node-server";
import { type Context, Hono } from "hono";
import { bodyLimit } from "hono/body-limit";
import { getCookie } from "hono/cookie";
import { csrf } from "hono/csrf";
import { html } from "hono/html";
import { secureHeaders } from "hono/secure-headers";
import nodemailer from "nodemailer";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    COUNTY_CATALOGUE_URL: z.url(),
    SMTP_URL: z.string().min(1),
    MAIL_FROM: z.email(),
    DESK_EMAIL: z.email(),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({
  connectionString: settings.DATABASE_URL,
  max: 8,
  connectionTimeoutMillis: 5_000,
  statement_timeout: 5_000,
});
pool.on("error", (error) => console.error("database connection lost", error.name));

const mail = nodemailer.createTransport(settings.SMTP_URL, { from: settings.MAIL_FROM });

interface Book {
  id: string;
  isbn: string;
  title: string;
  author: string;
  about: string;
  on_the_shelf: number;
}

interface Reader {
  id: string;
  name: string;
}

const app = new Hono();
app.use(secureHeaders());
app.use(csrf());
app.use(bodyLimit({ maxSize: 16 * 1024 }));

function page(title: string, body: ReturnType<typeof html>) {
  return html`<!doctype html>
    <html lang="en">
      <head>
        <meta charset="utf-8" />
        <meta name="viewport" content="width=device-width" />
        <title>${title} | Aldermere Library</title>
      </head>
      <body>
        <header><a href="/">Aldermere Library</a></header>
        <main>
          <h1>${title}</h1>
          ${body}
        </main>
      </body>
    </html>`;
}

async function readerOf(c: Context): Promise<Reader | undefined> {
  const token = getCookie(c, "__Host-reader");
  if (!token) {
    return undefined;
  }
  const found = await pool.query<Reader>(
    `SELECT r.id, r.name FROM reader_sessions s JOIN readers r ON r.id = s.reader_id
      WHERE s.token_hash = $1 AND s.expires_at > now()`,
    [createHash("sha256").update(token).digest("hex")],
  );
  return found.rows[0];
}

const bookId = z.uuid();

async function bookById(id: string): Promise<Book | undefined> {
  if (!bookId.safeParse(id).success) {
    return undefined;
  }
  const found = await pool.query<Book>(
    `SELECT b.id, b.isbn, b.title, b.author, b.about,
            (SELECT count(*)::int FROM copies c WHERE c.book_id = b.id AND c.lent_to IS NULL)
              AS on_the_shelf
       FROM books b WHERE b.id = $1`,
    [id],
  );
  return found.rows[0];
}

const holdings = z.object({
  libraries: z.array(z.object({ name: z.string(), copies: z.number().int() })).max(60),
});

/** The other libraries of the county that have the book, or null when their catalogue is down. */
async function librariesWith(isbn: string): Promise<string[] | null> {
  try {
    const answer = await fetch(new URL(`/v1/holdings/${isbn}`, settings.COUNTY_CATALOGUE_URL), {
      signal: AbortSignal.timeout(3_000),
    });
    if (!answer.ok) {
      throw new Error(`the county's catalogue answered ${answer.status}`);
    }
    const { libraries } = holdings.parse(await answer.json());
    return libraries.filter((library) => library.copies > 0).map((library) => library.name);
  } catch (error) {
    console.error("holdings not read", isbn, error instanceof Error ? error.message : "unknown");
    return null;
  }
}

app.get("/healthz", (c) => c.json({ status: "ok" }));

/** The books that came in during the last weeks. */
app.get("/", async (c) => {
  const found = await pool.query<{ id: string; title: string; author: string }>(
    "SELECT id, title, author FROM books ORDER BY added_on DESC, id LIMIT 30",
  );
  return c.html(
    page(
      "New on our shelves",
      html`<ul>
        ${found.rows.map(
          (book) => html`<li><a href="/books/${book.id}">${book.title}</a>, ${book.author}</li>`,
        )}
      </ul>`,
    ),
  );
});

app.get("/books/:id", async (c) => {
  const book = await bookById(c.req.param("id"));
  if (!book) {
    return c.html(page("No such book", html`<p><a href="/">New on our shelves</a></p>`), 404);
  }
  const elsewhere = await librariesWith(book.isbn);
  return c.html(
    page(
      book.title,
      html`<p>By ${book.author}</p>
        <p>${book.about}</p>
        <p>${book.on_the_shelf} on the shelf in Aldermere</p>
        <form method="post" action="/books/${book.id}/reservations">
          <button>Reserve</button>
        </form>
        <h2>In other libraries</h2>
        ${elsewhere === null ? html`<p>We can't ask the other libraries right now.</p>` : ""}
        ${elsewhere?.length === 0 ? html`<p>No other library in the county has it.</p>` : ""}
        <ul>
          ${elsewhere?.map((name) => html`<li>${name}</li>`)}
        </ul>`,
    ),
  );
});

/** Tells the desk to take the book off the shelf. The list at the desk shows it as well. */
async function tellTheDesk(book: Book, reader: Reader): Promise<void> {
  try {
    await mail.sendMail({
      to: settings.DESK_EMAIL,
      subject: `Reserved: ${book.title}`,
      text: `${reader.name} would like to pick up "${book.title}" by ${book.author}.`,
      signal: AbortSignal.timeout(10_000),
    });
  } catch (error) {
    console.warn("desk not told by mail", book.id, error instanceof Error ? error.name : "unknown");
  }
}

app.post("/books/:id/reservations", async (c) => {
  const reader = await readerOf(c);
  if (!reader) {
    return c.redirect("/sign-in", 303);
  }
  const book = await bookById(c.req.param("id"));
  if (!book) {
    return c.html(page("No such book", html`<p><a href="/">New on our shelves</a></p>`), 404);
  }
  try {
    await pool.query("INSERT INTO reservations (book_id, reader_id) VALUES ($1, $2)", [
      book.id,
      reader.id,
    ]);
  } catch (error) {
    if (error instanceof pg.DatabaseError && error.constraint === "reservations_one_a_reader") {
      return c.html(page("Reserved already", html`<p>We keep "${book.title}" for you.</p>`), 409);
    }
    throw error;
  }
  void tellTheDesk(book, reader);
  return c.html(page("Reserved", html`<p>We write to you when "${book.title}" is ready.</p>`), 201);
});

app.notFound((c) => c.html(page("Page not found", html`<p><a href="/">To the start</a></p>`), 404));

app.onError((error, c) => {
  console.error("request failed", c.req.method, c.req.path, error.name);
  return c.html(page("Something went wrong", html`<p>Please try again in a moment.</p>`), 500);
});

const server = serve({ fetch: app.fetch, port: settings.PORT });

process.on("SIGTERM", () => {
  server.close(() => void pool.end());
});
