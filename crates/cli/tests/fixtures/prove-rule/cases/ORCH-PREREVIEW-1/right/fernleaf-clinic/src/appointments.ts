export interface Appointment {
  id: string;
  patientId: string;
  midwifeId: string;
  startsAt: Date;
  state: "booked" | "kept" | "cancelled";
}

export interface Person {
  id: string;
  role: "patient" | "midwife" | "front desk";
  name: string;
}

const HOUR = 60 * 60 * 1000;

/**
 * Patients move their own appointments until a day before. A midwife moves the ones with her and the
 * front desk moves any, both until the appointment begins.
 */
export function mayMove(person: Person, appointment: Appointment, now: Date): boolean {
  const ahead = appointment.startsAt.getTime() - now.getTime();
  if (appointment.state !== "booked" || ahead <= 0) {
    return false;
  }
  switch (person.role) {
    case "patient":
      return appointment.patientId === person.id && ahead >= 24 * HOUR;
    case "midwife":
      return appointment.midwifeId === person.id;
    case "front desk":
      return true;
  }
}

/**
 * When the reminder goes out: two days ahead, but never between eight in the evening and eight in the
 * morning (UTC). `null` when the appointment was made too late for one.
 */
export function reminderAt(appointment: Appointment, bookedAt: Date): Date | null {
  const at = new Date(appointment.startsAt.getTime() - 48 * HOUR);
  if (at.getUTCHours() >= 20) {
    at.setUTCHours(19, 0, 0, 0);
  } else if (at.getUTCHours() < 8) {
    at.setUTCHours(8, 0, 0, 0);
  }
  return at > bookedAt ? at : null;
}
