const money = new Intl.NumberFormat("en-IE", { style: "currency", currency: "EUR" });
const day = new Intl.DateTimeFormat("en-GB", { weekday: "short", day: "numeric", month: "short", year: "numeric" });
const moment = new Intl.DateTimeFormat("en-GB", {
  weekday: "short",
  day: "numeric",
  month: "short",
  hour: "2-digit",
  minute: "2-digit",
});

export const euros = (cents: number) => money.format(cents / 100);
export const onDay = (when: string) => day.format(new Date(when));
export const atTime = (when: string) => moment.format(new Date(when));

export const BOOKING_WORDS: Record<string, string> = {
  reserved: "Waiting for your payment",
  paid: "Paid",
  waiting: "On the waiting list",
  cancelled: "Given back",
};

export const PASS_WORDS: Record<string, string> = {
  ten: "Ten visits",
  month: "One month",
  year: "One year",
};
