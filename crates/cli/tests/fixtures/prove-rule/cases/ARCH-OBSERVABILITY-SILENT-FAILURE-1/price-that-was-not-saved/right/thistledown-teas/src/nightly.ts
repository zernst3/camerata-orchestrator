import { createReadStream } from "node:fs";
import { readdir, rename, stat } from "node:fs/promises";
import { join } from "node:path";
import { createInterface } from "node:readline/promises";

import nodemailer from "nodemailer";
import pg from "pg";
import { pino } from "pino";
import { z } from "zod";

/**
 * The night run of Thistledown Teas. Each importer leaves one price list, a file with one JSON
 * object a line. The run takes the new purchase prices over and mails the buyers a summary.
 */

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    SMTP_URL: z.string().min(1),
    MAIL_FROM: z.email(),
    BUYERS_EMAIL: z.email(),
    INBOX: z.string().min(1),
    ARCHIVE: z.string().min(1),
  })
  .parse(process.env);

const MOST_BYTES = 20 * 1024 * 1024;
const LOCK_FILE = join(settings.INBOX, ".uploading");

const log = pino({ name: "nightly-prices", redact: ["err.detail", "err.where"] });

const pool = new pg.Pool({
  connectionString: settings.DATABASE_URL,
  max: 2,
  statement_timeout: 10_000,
});
pool.on("error", (error) => log.error({ err: error }, "database connection lost"));

const priceLine = z.object({
  sku: z.string().trim().min(1).max(40),
  centsPerKilo: z.number().int().positive().max(5_000_000),
  validFrom: z.iso.date(),
});
type PriceLine = z.infer<typeof priceLine>;

type Summary = {
  importer: string;
  saved: number;
  unknown: string[];
  unreadable: number;
  failed: string[];
};

/** One line of a list, or null when it is no price: the lists carry titles and empty lines too. */
function readLine(text: string): PriceLine | null {
  try {
    const parsed = priceLine.safeParse(JSON.parse(text));
    return parsed.success ? parsed.data : null;
  } catch {
    return null;
  }
}

/** Says whether we sell the tea. Writing the same price twice changes nothing. */
async function savePrice(importer: string, line: PriceLine): Promise<boolean> {
  const saved = await pool.query(
    `INSERT INTO purchase_prices (tea_id, importer, cents_per_kilo, valid_from)
     SELECT id, $2, $3::int, $4::date FROM teas WHERE sku = $1
     ON CONFLICT (tea_id, importer, valid_from)
       DO UPDATE SET cents_per_kilo = excluded.cents_per_kilo`,
    [line.sku, importer, line.centsPerKilo, line.validFrom],
  );
  return saved.rowCount === 1;
}

async function takeOver(importer: string, path: string): Promise<Summary> {
  const summary: Summary = { importer, saved: 0, unknown: [], unreadable: 0, failed: [] };
  const lines = createInterface({ input: createReadStream(path, "utf8"), crlfDelay: Infinity });
  for await (const text of lines) {
    const line = readLine(text);
    if (!line) {
      summary.unreadable += text.trim() === "" ? 0 : 1;
      continue;
    }
    try {
      if (await savePrice(importer, line)) {
        summary.saved += 1;
      } else {
        summary.unknown.push(line.sku);
      }
    } catch (error) {
      log.error({ err: error, importer, sku: line.sku }, "price not saved");
      summary.failed.push(line.sku);
    }
  }
  return summary;
}

/** An importer's program holds this file while it writes. We look again a few times. */
async function uploadsAreDone(): Promise<boolean> {
  for (let look = 0; look < 10; look += 1) {
    const held = await stat(LOCK_FILE).catch((error: NodeJS.ErrnoException) => {
      if (error.code === "ENOENT") {
        return undefined;
      }
      throw error;
    });
    if (!held) {
      return true;
    }
    await new Promise((resolve) => setTimeout(resolve, 60_000));
  }
  return false;
}

function asText(summaries: Summary[]): string {
  const parts = summaries.map(({ importer, saved, unknown, unreadable, failed }) => {
    const lines = [`${importer}: ${saved} prices taken over`];
    if (unknown.length > 0) {
      lines.push(`  Teas that we don't sell: ${unknown.slice(0, 20).join(", ")}`);
    }
    if (unreadable > 0) {
      lines.push(`  Lines without a price: ${unreadable}`);
    }
    if (failed.length > 0) {
      lines.push(`  Not saved, please enter by hand: ${failed.slice(0, 20).join(", ")}`);
    }
    return lines.join("\n");
  });
  return parts.length > 0 ? parts.join("\n\n") : "No importer has sent a price list.";
}

async function mailBuyers(summaries: Summary[]): Promise<void> {
  const mail = nodemailer.createTransport(settings.SMTP_URL, { from: settings.MAIL_FROM });
  await mail.sendMail({
    to: settings.BUYERS_EMAIL,
    subject: "Purchase prices of last night",
    text: asText(summaries),
    signal: AbortSignal.timeout(30_000),
  });
}

async function main(): Promise<void> {
  if (!(await uploadsAreDone())) {
    throw new Error("an importer is still uploading");
  }
  const night = new Date().toISOString().slice(0, 10);
  const summaries: Summary[] = [];
  for (const name of (await readdir(settings.INBOX)).sort()) {
    const importer = /^([a-z0-9-]{2,40})\.jsonl$/.exec(name)?.[1];
    if (!importer) {
      continue;
    }
    const path = join(settings.INBOX, name);
    const { size } = await stat(path);
    if (size > MOST_BYTES) {
      log.warn({ importer, size }, "price list is too large and stays where it is");
      continue;
    }
    const summary = await takeOver(importer, path);
    summaries.push(summary);
    log.info({ importer, saved: summary.saved }, "price list taken over");
    await rename(path, join(settings.ARCHIVE, `${night}-${name}`));
  }
  await mailBuyers(summaries);
}

try {
  await main();
} catch (error) {
  log.error({ err: error }, "night run stopped");
  process.exitCode = 1;
} finally {
  await pool.end();
}
