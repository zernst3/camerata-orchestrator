export interface Member {
  id: string;
  name: string;
  email: string;
  phone: string;
  membershipNumber: string;
}

export interface CourtPreferences {
  surface: "clay" | "hard" | "grass";
  startOfDay: string;
}

export interface OpeningHours {
  weekday: string;
  from: string;
  to: string;
}

const openingHours = ref<OpeningHours[]>([
  { weekday: "Monday to Friday", from: "07:00", to: "22:00" },
  { weekday: "Saturday", from: "08:00", to: "20:00" },
  { weekday: "Sunday", from: "08:00", to: "18:00" },
]);

/** The hours on the club's notice board, the same for everyone who opens the site. */
export function useOpeningHours() {
  return readonly(openingHours);
}

/** The signed-in member, or null for a guest. */
export function useMember() {
  const member = useState<Member | null>("member", () => null);
  return member;
}

/** How the member likes to play. Guests start with the club's usual choice. */
export function useCourtPreferences() {
  const preferences = useState<CourtPreferences>("court-preferences", () => ({
    surface: "clay",
    startOfDay: "17:00",
  }));
  return preferences;
}

export function useBookingName() {
  const member = useMember();
  return computed(() => member.value?.name ?? "Guest");
}
