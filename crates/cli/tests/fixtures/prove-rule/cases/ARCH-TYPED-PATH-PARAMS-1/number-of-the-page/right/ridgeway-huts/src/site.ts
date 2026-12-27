import { serve } from "@hono/node-server";
import { Hono } from "hono";
import { html } from "hono/html";
import { secureHeaders } from "hono/secure-headers";
import pg from "pg";

const databaseUrl = process.env.DATABASE_URL;
if (!databaseUrl) {
  throw new Error("DATABASE_URL is missing");
}

const pool = new pg.Pool({
  connectionString: databaseUrl,
  max: 10,
  connectionTimeoutMillis: 5_000,
  statement_timeout: 5_000,
});
pool.on("error", (error) => console.error("database connection lost", error.name));

const regions = ["north", "east", "south", "west"] as const;
const PAGE_SIZE = 20;
const LARGEST_GROUP = 40;
const LAST_PAGE = 100;

interface FreeHut {
  slug: string;
  name: string;
  region: string;
  altitude_m: number;
  free: number;
}

interface Hut {
  id: number;
  name: string;
  region: string;
  altitude_m: number;
  beds: number;
  way_up: string;
}

const app = new Hono();
app.use(secureHeaders());

function page(title: string, body: ReturnType<typeof html>) {
  return html`<!doctype html>
    <html lang="en">
      <head>
        <meta charset="utf-8" />
        <meta name="viewport" content="width=device-width" />
        <title>${title} | Ridgeway Huts</title>
      </head>
      <body>
        <header><a href="/">Ridgeway Huts</a></header>
        <main>
          <h1>${title}</h1>
          ${body}
        </main>
      </body>
    </html>`;
}

/** The date in the mountains, as `2027-07-03`. */
function today(): string {
  return new Intl.DateTimeFormat("sv-SE", { timeZone: "Europe/Vienna" }).format(new Date());
}

/** The night that was asked for when it is a real date from today on, else tonight. */
function nightFrom(text: string | undefined): string {
  const tonight = today();
  if (!text || !/^\d{4}-\d{2}-\d{2}$/.test(text)) {
    return tonight;
  }
  const day = new Date(`${text}T00:00:00Z`);
  const real = !Number.isNaN(day.getTime()) && day.toISOString().startsWith(text);
  return real && text >= tonight ? text : tonight;
}

app.get("/healthz", (c) => c.json({ status: "ok" }));

/** The huts that still have a bed for one night. */
app.get("/", async (c) => {
  const night = nightFrom(c.req.query("night"));
  const region = regions.find((known) => known === c.req.query("region")) ?? null;
  const people = Number.parseInt(c.req.query("group") ?? "1", 10);
  const group = people >= 1 && people <= LARGEST_GROUP ? people : 1;
  const asked = Number.parseInt(c.req.query("page") ?? "1", 10);
  const number = asked >= 1 && asked <= LAST_PAGE ? asked : 1;

  const found = await pool.query<FreeHut>(
    `SELECT h.slug, h.name, h.region, h.altitude_m,
            (h.beds - coalesce(sum(b.beds), 0))::int AS free
       FROM huts h
       LEFT JOIN bookings b ON b.hut_id = h.id AND b.night = $1
      WHERE $2::text IS NULL OR h.region = $2
      GROUP BY h.id
     HAVING h.beds > coalesce(sum(b.beds), 0)
      ORDER BY h.name, h.id
      LIMIT $3 OFFSET $4`,
    [night, region, PAGE_SIZE + 1, (number - 1) * PAGE_SIZE],
  );
  const huts = found.rows.slice(0, PAGE_SIZE);
  const next = new URLSearchParams({
    night,
    region: region ?? "",
    group: String(group),
    page: String(number + 1),
  });

  return c.html(
    page(
      "Free beds",
      html`<form>
          <label>Night <input type="date" name="night" value="${night}" min="${today()}" /></label>
          <label>
            Region
            <select name="region">
              <option value="">all</option>
              ${regions.map(
                (name) => html`<option ${name === region ? "selected" : ""}>${name}</option>`,
              )}
            </select>
          </label>
          <label>People <input type="number" name="group" value="${group}" min="1" max="40" /></label>
          <button>Show</button>
        </form>
        ${huts.length === 0 && number === 1 ? html`<p>Every hut is full that night.</p>` : ""}
        ${huts.length === 0 && number > 1 ? html`<p>There are no more free beds.</p>` : ""}
        <ul>
          ${huts.map(
            (hut) => html`<li>
              <a href="/huts/${hut.slug}?night=${night}">${hut.name}</a>, ${hut.region},
              ${hut.altitude_m} m: ${hut.free} free,
              ${hut.free >= group ? "room for all of you" : "too small for your group"}
            </li>`,
          )}
        </ul>
        ${found.rows.length > PAGE_SIZE ? html`<a href="/?${next.toString()}">More huts</a>` : ""}`,
    ),
  );
});

/** One hut with the way up and the beds of the two weeks from the night on. */
app.get("/huts/:slug", async (c) => {
  const night = nightFrom(c.req.query("night"));
  const found = await pool.query<Hut>(
    "SELECT id, name, region, altitude_m, beds, way_up FROM huts WHERE slug = $1",
    [c.req.param("slug")],
  );
  const hut = found.rows[0];
  if (!hut) {
    return c.html(page("No such hut", html`<p><a href="/">See all huts with free beds</a></p>`), 404);
  }
  const nights = await pool.query<{ night: string; free: number }>(
    `SELECT to_char(d, 'YYYY-MM-DD') AS night,
            ($2::int - coalesce(sum(b.beds), 0))::int AS free
       FROM generate_series($3::date, $3::date + 13, interval '1 day') AS d
       LEFT JOIN bookings b ON b.hut_id = $1 AND b.night = d::date
      GROUP BY d ORDER BY d`,
    [hut.id, hut.beds, night],
  );
  return c.html(
    page(
      hut.name,
      html`<p>${hut.altitude_m} m, region ${hut.region}, ${hut.beds} beds</p>
        <p>${hut.way_up}</p>
        <table>
          <tr><th>Night</th><th>Free beds</th></tr>
          ${nights.rows.map((n) => html`<tr><td>${n.night}</td><td>${n.free}</td></tr>`)}
        </table>
        <p>Call the hut to book. The warden answers from 7 to 9 in the evening.</p>`,
    ),
  );
});

app.notFound((c) => c.html(page("Page not found", html`<p><a href="/">To the huts</a></p>`), 404));

app.onError((error, c) => {
  console.error("request failed", c.req.path, error.name);
  return c.html(page("Something went wrong", html`<p>Please try again in a moment.</p>`), 500);
});

const server = serve({ fetch: app.fetch, port: Number(process.env.PORT ?? 8080) });

for (const signal of ["SIGINT", "SIGTERM"] as const) {
  process.once(signal, () => {
    server.close(() => void pool.end());
  });
}
