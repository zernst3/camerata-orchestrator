/** Opening and closing in minutes after midnight, from Sunday on. Nothing on Mondays. */
const week: readonly (readonly [number, number] | null)[] = [
  [8 * 60, 12 * 60],
  null,
  [7 * 60, 18 * 60],
  [7 * 60, 18 * 60],
  [7 * 60, 18 * 60],
  [7 * 60, 18 * 60],
  [7 * 60, 14 * 60],
];

const days = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

const clock = (minutes: number) =>
  `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, "0")}`;

/** What the page says about the shop for a weekday (0 is Sunday) and a time at the bakery. */
export function openingLine(weekday: number, minutes: number): string {
  const today = week[weekday];
  if (today && minutes < today[0]) {
    return `Opens today at ${clock(today[0])}`;
  }
  if (today && minutes < today[1]) {
    return `Open until ${clock(today[1])}`;
  }
  for (let ahead = 1; ahead <= 7; ahead += 1) {
    const day = (weekday + ahead) % 7;
    const hours = week[day];
    if (hours) {
      return `Closed, opens on ${days[day]} at ${clock(hours[0])}`;
    }
  }
  return "Closed";
}

/** The weekday and the minutes after midnight in the bakery's own town. */
export function atTheBakery(now: Date): [number, number] {
  const parts = new Intl.DateTimeFormat("en-GB", {
    timeZone: "Europe/Dublin",
    weekday: "long",
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
  }).formatToParts(now);
  const part = (type: string) => parts.find((p) => p.type === type)?.value ?? "";
  return [days.indexOf(part("weekday")), Number(part("hour")) * 60 + Number(part("minute"))];
}
