export interface Visit {
  startsAt: Date;
  remindedAt: Date | null;
}

export function needsReminder(visit: Visit, now: Date): boolean {
  const hours = (visit.startsAt.getTime() - now.getTime()) / 3_600_000;
  return visit.remindedAt === null && hours > 0 && hours <= 24;
}
