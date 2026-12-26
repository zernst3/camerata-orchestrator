/**
 * Whether a taproom is open at a moment, by the clock of the taproom.
 *
 * `hours` holds one entry for each weekday, Sunday first: the minutes after midnight at which it opens
 * and closes, or `null` on a day off. A taproom that closes after midnight has a `closes` above 1440.
 */
export function isOpen(hours, weekday, minute) {
  const today = hours[weekday];
  if (today && minute >= today.opens && minute < today.closes) {
    return true;
  }
  const yesterday = hours[(weekday + 6) % 7];
  return Boolean(yesterday && minute + 1440 < yesterday.closes);
}
