#!/usr/bin/env node
import { readFile, writeFile } from "node:fs/promises";

import { program } from "commander";
import { parse } from "csv-parse/sync";

const AREAS = ["gate", "river-stage", "lantern-workshop", "first-aid", "clean-up"];
const LONGEST_DAY = 10;
const MINUTES = /^([01]\d|2[0-3]):([0-5]\d)$/;

/** Something in the crew's list that a person has to put right. */
class ListProblem extends Error {}

function minutesOf(time, line) {
  const match = MINUTES.exec(time);
  if (!match) {
    throw new ListProblem(`Line ${line}: "${time}" is no time like 09:30`);
  }
  return Number(match[1]) * 60 + Number(match[2]);
}

function clock(minutes) {
  const hour = Math.floor(minutes / 60) % 24;
  return `${String(hour).padStart(2, "0")}:${String(minutes % 60).padStart(2, "0")}`;
}

function shiftOf(row, line) {
  if (!AREAS.includes(row.area)) {
    throw new ListProblem(`Line ${line}: there is no area "${row.area}"`);
  }
  const from = minutesOf(row.from, line);
  let to = minutesOf(row.to, line);
  if (to <= from) {
    // The river stage closes after midnight.
    to += 24 * 60;
  }
  return { name: row.name, area: row.area, day: row.day, from, to };
}

async function readShifts(path) {
  const text = await readFile(path, "utf8");
  const rows = parse(text, { bom: true, columns: true, skip_empty_lines: true, trim: true });
  // The first line of the file holds the names of the columns.
  return rows.map((row, n) => shiftOf(row, n + 2));
}

function groupBy(items, keyOf) {
  const groups = new Map();
  for (const item of items) {
    const key = keyOf(item);
    const group = groups.get(key) ?? [];
    group.push(item);
    groups.set(key, group);
  }
  return groups;
}

function hoursOf(shifts) {
  let minutes = 0;
  for (const shift of shifts) {
    minutes += shift.to - shift.from;
  }
  return minutes / 60;
}

/** The shifts of one person that lie on top of each other, as pairs. */
function clashes(shifts) {
  const found = [];
  for (const mine of groupBy(shifts, (shift) => `${shift.day} ${shift.name}`).values()) {
    const inOrder = mine.toSorted((a, b) => a.from - b.from);
    let longest = inOrder[0];
    for (const next of inOrder.slice(1)) {
      if (next.from < longest.to) {
        found.push([longest, next]);
      }
      if (next.to > longest.to) {
        longest = next;
      }
    }
  }
  return found;
}

function longDays(shifts) {
  const days = groupBy(shifts, (shift) => `${shift.day} ${shift.name}`);
  return [...days.values()]
    .map((ofDay) => ({ name: ofDay[0].name, day: ofDay[0].day, hours: hoursOf(ofDay) }))
    .filter((day) => day.hours > LONGEST_DAY);
}

function describe(shift) {
  return `${shift.area} ${clock(shift.from)}-${clock(shift.to)}`;
}

function planOf(shifts, day) {
  const ofDay = shifts.filter((shift) => shift.day === day);
  const areas = groupBy(ofDay, (shift) => shift.area);
  const lines = [`# ${day}`, ""];
  for (const area of AREAS) {
    const crew = areas.get(area) ?? [];
    const total = hoursOf(crew);
    lines.push(`## ${area} (${crew.length} people, ${total} hours)`, "");
    for (const shift of crew.toSorted((a, b) => a.from - b.from)) {
      lines.push(`- ${clock(shift.from)} to ${clock(shift.to)}: ${shift.name}`);
    }
    lines.push("");
  }
  return lines.join("\n");
}

async function check(path) {
  const shifts = await readShifts(path);
  const pairs = clashes(shifts);
  const long = longDays(shifts);
  for (const [one, other] of pairs) {
    console.log(`${one.day}, ${one.name}: ${describe(one)} and ${describe(other)}`);
  }
  for (const { day, name, hours } of long) {
    console.log(`${day}, ${name}: ${hours} hours, and ${LONGEST_DAY} is the most`);
  }
  const count = pairs.length + long.length;
  let verdict;
  if (count === 0) {
    verdict = `All ${shifts.length} shifts are fine.`;
  } else if (count === 1) {
    verdict = "One thing needs a look.";
  } else {
    verdict = `${count} things need a look.`;
  }
  console.log(verdict);
  process.exitCode = count === 0 ? 0 : 1;
}

async function plan(path, day, options) {
  const text = planOf(await readShifts(path), day);
  if (options.out) {
    await writeFile(options.out, text, "utf8");
    console.log(`The plan for ${day} is in ${options.out}.`);
  } else {
    console.log(text);
  }
}

program.name("crew").description("Checks and prints the crew plan of the lantern festival");
program
  .command("check")
  .argument("<list>", "the crew's list, exported as CSV")
  .description("find people who are planned twice at once or for too long")
  .action(check);
program
  .command("plan")
  .argument("<list>", "the crew's list, exported as CSV")
  .argument("<day>", "the day, as it is written in the list")
  .option("-o, --out <file>", "write the plan into a file")
  .description("print who works where on one day")
  .action(plan);

try {
  await program.parseAsync();
} catch (error) {
  if (!(error instanceof ListProblem) && error.code !== "ENOENT") {
    throw error;
  }
  console.error(error.message);
  process.exitCode = 2;
}
