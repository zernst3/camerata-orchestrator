/** The address of a page of this site, or the start page when `value` is none. */
export function pageOfThisSite(value: string | null): string {
  const start = window.location.origin;
  try {
    const url = new URL(value ?? "/", start);
    return url.origin === start ? url.href : start;
  } catch {
    return start;
  }
}
