/**
 * Makes the monthly power bills of the berths at Pellow Quay.
 *
 *     npm run bills -- readings.csv contacts.json 2026-11 bills-2026-11.json
 *
 * The harbour master walks along the pontoons with a tablet and exports the readings as a CSV file
 * with the columns berth, boat, ampere, last and current. The meters show whole kilowatt hours.
 */
import { readFile, rename, writeFile } from "node:fs/promises";

import { parse } from "csv-parse/sync";

const CENTS_PER_KWH = 41;
/** What a month costs at a berth whose meter was changed and has nothing to show yet. */
const NEW_METER_CENTS = 900;

const COLUMNS = ["berth", "boat", "ampere", "last", "current"];
const BERTH = /^[A-F]\d{1,2}$/;
const WHOLE_NUMBER = /^(0|[1-9]\d{0,6})$/;

const euros = new Intl.NumberFormat("en-IE", { style: "currency", currency: "EUR" });

/** Stops with a sentence that the office can act on. */
class InputProblem extends Error {}

/** Reads the export. Every value of a row is a text, and a cell nobody filled in is an empty one. */
async function readReadings(path) {
  const rows = parse(await readFile(path, "utf8"), {
    bom: true,
    columns: true,
    skip_empty_lines: true,
    trim: true,
  });
  const berths = new Set();
  rows.forEach((row, index) => {
    const line = index + 2;
    const missing = COLUMNS.filter((column) => !(column in row));
    if (missing.length > 0) {
      throw new InputProblem(`The readings have no column ${missing.join(", ")}.`);
    }
    if (!BERTH.test(row.berth) || berths.has(row.berth)) {
      throw new InputProblem(`Line ${line}: "${row.berth}" is no berth or stands there twice.`);
    }
    if (!WHOLE_NUMBER.test(row.last)) {
      throw new InputProblem(`Line ${line}: the last reading "${row.last}" is no whole number.`);
    }
    for (const column of ["ampere", "current"]) {
      if (row[column] !== "" && !WHOLE_NUMBER.test(row[column])) {
        throw new InputProblem(`Line ${line}: "${row[column]}" under ${column} is no whole number.`);
      }
    }
    berths.add(row.berth);
  });
  return rows;
}

/** The mail address for each berth. Two boats may have the same name, so the berth is the key. */
async function readContacts(path) {
  const entries = JSON.parse(await readFile(path, "utf8"));
  if (!Array.isArray(entries)) {
    throw new InputProblem("The contacts are no list.");
  }
  return new Map(entries.map((entry) => [entry.berth, entry.email]));
}

/** What the overview says about the socket of a berth. The office writes 0 for a shared one. */
function socketText(row) {
  if (row.ampere === "0") {
    return "shared socket";
  }
  if (row.ampere === "") {
    return "not written down";
  }
  return `${row.ampere} A`;
}

/** One line of the overview that hangs in the office. */
function overviewLine(row) {
  return [row.berth.padEnd(4), row.boat.padEnd(24), socketText(row)].join(" ");
}

/**
 * The bill of one berth, or the reason why there is none this month.
 *
 * @returns {{ kwh: number, cents: number } | { open: string }}
 */
function billOf(row) {
  if (row.current === "0") {
    return { kwh: 0, cents: NEW_METER_CENTS };
  }
  if (row.current === "") {
    return { open: "not read yet" };
  }
  const kwh = Number(row.current) - Number(row.last);
  if (kwh < 0) {
    return { open: `the meter went from ${row.last} back to ${row.current}` };
  }
  return { kwh, cents: kwh * CENTS_PER_KWH };
}

function makeBills(rows, contacts, month) {
  const bills = [];
  const open = [];
  for (const row of rows) {
    const result = billOf(row);
    if ("open" in result) {
      open.push({ berth: row.berth, boat: row.boat, reason: result.open });
      continue;
    }
    bills.push({
      number: `${month}-${row.berth}`,
      berth: row.berth,
      boat: row.boat,
      kwh: result.kwh,
      cents: result.cents,
      email: contacts.get(row.berth),
    });
  }
  return { bills, open };
}

/** Writes a file beside the old one first, so a full disk never leaves half a list behind. */
async function writeBills(path, bills) {
  const draft = `${path}.new`;
  await writeFile(draft, `${JSON.stringify(bills, null, 2)}\n`, { mode: 0o600 });
  await rename(draft, path);
}

function report({ bills, open }) {
  const total = bills.reduce((sum, bill) => sum + bill.cents, 0);
  console.log(`${bills.length} bills, ${euros.format(total / 100)} in all.`);

  const onPaper = bills.filter((bill) => bill.email == null);
  if (onPaper.length > 0) {
    console.log(`To print, because no mail address is known: ${onPaper.map((b) => b.boat).join(", ")}`);
  }

  if (open.length == 0) {
    console.log("Every berth has its bill.");
    return;
  }
  console.log("Still open:");
  for (const { berth, boat, reason } of open) {
    console.log(`  ${berth} ${boat}: ${reason}`);
  }
}

async function main([readingsPath, contactsPath, month, billsPath]) {
  if (!readingsPath || !contactsPath || !billsPath || !/^\d{4}-(0[1-9]|1[0-2])$/.test(month)) {
    throw new InputProblem("Usage: npm run bills -- readings.csv contacts.json 2026-11 bills.json");
  }
  const [rows, contacts] = await Promise.all([
    readReadings(readingsPath),
    readContacts(contactsPath),
  ]);

  console.log(`Berths in ${month}`);
  for (const row of rows) {
    console.log(overviewLine(row));
  }

  const result = makeBills(rows, contacts, month);
  await writeBills(billsPath, result.bills);
  report(result);
}

try {
  await main(process.argv.slice(2));
} catch (error) {
  console.error(error instanceof InputProblem ? error.message : error);
  process.exitCode = 1;
}
