"use strict";

/**
 * The passes of the climbing hall. A pass is a plain record; whoever calls these functions stores
 * what they return.
 */
const { randomUUID } = require("node:crypto");

const DAY = 24 * 60 * 60 * 1000;

const KINDS = {
  tenEntries: { entries: 10, days: 365, cents: 11000 },
  month: { entries: null, days: 30, cents: 5900 },
  taster: { entries: 1, days: 14, cents: 900 },
};

/** A new pass of the given kind. It is valid from the moment it is sold. */
function sellPass(kind, member) {
  const terms = KINDS[kind];
  if (!terms) {
    throw new RangeError(`There is no pass of the kind ${kind}.`);
  }
  const soldAt = new Date();
  return {
    id: randomUUID(),
    kind,
    member,
    entries: terms.entries,
    soldAt: soldAt.toISOString(),
    validUntil: new Date(soldAt.getTime() + terms.days * DAY).toISOString(),
  };
}

/** Whole days until the pass runs out, counted from `day`. A pass that has run out has 0. */
function daysLeft(pass, day) {
  return Math.max(0, Math.ceil((Date.parse(pass.validUntil) - day.getTime()) / DAY));
}

/**
 * Counts a visit, or says why the pass doesn't cover it. A pass with a number of entries comes back
 * with one entry less. The desk lets people in either way and talks about the pass with them.
 */
function countVisit(pass) {
  if (Date.parse(pass.validUntil) <= Date.now()) {
    return { covered: false, reason: "run out" };
  }
  if (pass.entries === null) {
    return { covered: true, pass };
  }
  if (pass.entries < 1) {
    return { covered: false, reason: "no entries left" };
  }
  return { covered: true, pass: { ...pass, entries: pass.entries - 1 } };
}

/**
 * What a member gets back who hands in a pass early: the unused days or, when that is less, the
 * unused entries. A fee of 5 euros is taken off.
 */
function refundCents(pass, day) {
  const terms = KINDS[pass.kind];
  const byDays = Math.floor((terms.cents * Math.min(daysLeft(pass, day), terms.days)) / terms.days);
  const byEntries =
    terms.entries === null ? terms.cents : Math.floor((terms.cents * pass.entries) / terms.entries);
  return Math.max(0, Math.min(byDays, byEntries) - 500);
}

module.exports = { countVisit, daysLeft, refundCents, sellPass };
