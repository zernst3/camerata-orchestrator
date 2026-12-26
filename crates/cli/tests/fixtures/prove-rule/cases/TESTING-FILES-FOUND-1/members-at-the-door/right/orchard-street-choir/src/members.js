"use strict";

/** The members of the choir: signing in, the name badges and the seating plan of a concert. */
const { randomBytes, scrypt, timingSafeEqual } = require("node:crypto");
const { promisify } = require("node:util");

const derive = promisify(scrypt);

const KEY_LENGTH = 32;
const COST = { N: 2 ** 17, r: 8, p: 1, maxmem: 2 ** 28 };
const WRONG_TRIES = 5;
const PAUSE = 15 * 60 * 1000;

async function hashPassword(password) {
  const salt = randomBytes(16);
  const key = await derive(password.normalize("NFKC"), salt, KEY_LENGTH, COST);
  return `${salt.toString("base64")}:${key.toString("base64")}`;
}

async function fitsPassword(password, stored) {
  const [salt, key] = stored.split(":").map((part) => Buffer.from(part, "base64"));
  const other = await derive(password.normalize("NFKC"), salt, KEY_LENGTH, COST);
  return timingSafeEqual(key, other);
}

/** Compared with when nobody has the address, so that both answers take the same time. */
const nobody = hashPassword(randomBytes(16).toString("hex"));

/**
 * Checks an address and a password.
 *
 * `store` keeps the members: `memberByEmail(email)`, `countTry(email, since)`, which adds one try and
 * returns how many there were since then, and `forgetTries(email)`.
 *
 * @returns the member's id, or `null` for a wrong password, an unknown address or too many tries
 */
async function signIn(store, email, password, now) {
  const address = email.trim().toLowerCase();
  const tries = await store.countTry(address, new Date(now.getTime() - PAUSE));
  if (tries > WRONG_TRIES) {
    return null;
  }
  const member = await store.memberByEmail(address);
  const fits = await fitsPassword(password, member ? member.password : await nobody);
  if (!member || !fits || member.leftOn !== null) {
    return null;
  }
  await store.forgetTries(address);
  return member.id;
}

const VOICES = ["soprano", "alto", "tenor", "bass"];

/** What stands on the badge: the first name and, when two members share it, a letter more. */
function badgeName(member, members) {
  const [first, ...rest] = member.name.trim().split(/\s+/);
  const last = rest.at(-1);
  const shared = members.some(
    (other) => other.id !== member.id && other.name.trim().split(/\s+/)[0] === first,
  );
  return shared && last ? `${first} ${last[0]}.` : first;
}

/** Rows of `width` seats, voice by voice and the shorter singers in front. */
function seatingPlan(members, width) {
  const ordered = members.toSorted(
    (a, b) =>
      VOICES.indexOf(a.voice) - VOICES.indexOf(b.voice) ||
      a.heightCm - b.heightCm ||
      a.name.localeCompare(b.name, "en"),
  );
  const rows = [];
  for (let start = 0; start < ordered.length; start += width) {
    rows.push(ordered.slice(start, start + width).map((member) => badgeName(member, members)));
  }
  return rows;
}

module.exports = { badgeName, hashPassword, seatingPlan, signIn };
