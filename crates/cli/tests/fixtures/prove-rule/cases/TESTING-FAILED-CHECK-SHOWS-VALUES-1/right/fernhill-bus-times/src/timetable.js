/**
 * The timetable of the village bus. Times are minutes after midnight, so 7:40 is 460. The night
 * after a Saturday still counts as that Saturday, for the buses and the clock, so 0:10 is 1450 there.
 */

const MINUTES_PER_DAY = 1440;

/** The days on which the bus runs as on a Sunday. */
const HOLIDAYS = new Set([
  ...["2026-01-01", "2026-04-03", "2026-05-01", "2026-12-25", "2026-12-26"],
  ...["2027-01-01", "2027-03-26", "2027-05-01", "2027-12-25", "2027-12-26"],
]);

/** `7:40` as minutes after midnight. */
export function minutesOf(time) {
  const match = /^(\d{1,2}):([0-5]\d)$/.exec(time);
  if (!match) {
    throw new TypeError(`"${time}" is no time of the timetable.`);
  }
  return Number(match[1]) * 60 + Number(match[2]);
}

/** Minutes after midnight as `7:40`. A bus after midnight shows the time of the next day. */
export function timeOf(minutes) {
  const ofDay = minutes % MINUTES_PER_DAY;
  return `${Math.floor(ofDay / 60)}:${String(ofDay % 60).padStart(2, "0")}`;
}

export function isHoliday(day) {
  return HOLIDAYS.has(day);
}

/** Which of the three timetables is used on a day such as `2026-05-01`. */
export function planOf(day) {
  if (isHoliday(day)) {
    return "sunday";
  }
  const weekday = new Date(`${day}T00:00:00Z`).getUTCDay();
  if (weekday === 0) {
    return "sunday";
  }
  return weekday === 6 ? "saturday" : "weekday";
}

/** Every departure from `first` to `last`, one every `gap` minutes. */
export function departures({ first, last, gap }) {
  if (!Number.isInteger(gap) || gap < 1) {
    throw new RangeError("The gap between two buses is at least a minute.");
  }
  const times = [];
  for (let time = minutesOf(first); time <= minutesOf(last); time += gap) {
    times.push(time);
  }
  return times;
}

/** The next departure at or after `now`, or `undefined` when the last bus has left. */
export function nextBus(times, now) {
  return times.find((time) => time >= now);
}

/** When the bus is at each stop, for a departure and the minutes it drives between the stops. */
export function stopTimes(departure, stops) {
  let time = departure;
  return stops.map(({ name, drive }) => {
    time += drive;
    return { name, time };
  });
}

/** What the sign at the stop says. */
export function signText(times, now) {
  const next = nextBus(times, now);
  if (next === undefined) {
    return "No more buses today";
  }
  const wait = next - now;
  if (wait === 0) {
    return "The bus is here";
  }
  return wait < 60 ? `Next bus in ${wait} min` : `Next bus at ${timeOf(next)}`;
}
