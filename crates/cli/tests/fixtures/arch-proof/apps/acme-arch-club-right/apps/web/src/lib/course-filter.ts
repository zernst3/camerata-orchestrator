export interface CourseFilter {
  day: string;
  most: number | null;
  onlyFree: boolean;
}

/** What a list of courses shows before anybody has changed a thing. */
export const ALL_COURSES: CourseFilter = { day: "", most: null, onlyFree: false };

export interface CourseLine {
  id: string;
  title: string;
  summary: string;
  price_cents: number;
  seats: number;
  taken: number;
  starts_at: string;
  coach: string | null;
}

export function matches(course: CourseLine, filter: CourseFilter): boolean {
  if (filter.day && String(new Date(course.starts_at).getDay()) !== filter.day) return false;
  if (filter.most !== null && course.price_cents > filter.most * 100) return false;
  return !filter.onlyFree || course.taken < course.seats;
}
