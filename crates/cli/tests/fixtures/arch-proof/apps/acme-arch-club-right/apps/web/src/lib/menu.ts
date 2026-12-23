export interface MenuEntry {
  to: string;
  label: string;
}

export const MAIN_MENU: MenuEntry[] = [
  { to: "/courses", label: "Courses" },
  { to: "/courts", label: "Courts" },
  { to: "/coaches", label: "Coaches" },
  { to: "/scores", label: "Live scores" },
  { to: "/papers", label: "Papers" },
  { to: "/handbook", label: "Handbook" },
];

/** The entries at the side of the pages under "My account". */
export const ACCOUNT_MENU: MenuEntry[] = [
  { to: "/account", label: "About me" },
  { to: "/account/bookings", label: "My bookings" },
  { to: "/account/passes", label: "Passes" },
  { to: "/account/invoices", label: "Invoices" },
  { to: "/account/family", label: "My family" },
  { to: "/account/gifts", label: "Gifts" },
  { to: "/account/calendar", label: "My calendar" },
  { to: "/account/partners", label: "My programs" },
];

export const OFFICE_MENU: MenuEntry[] = [
  { to: "/office", label: "Today" },
  { to: "/office/members", label: "Members" },
  { to: "/office/invoices", label: "Invoices" },
  { to: "/office/refunds", label: "Refunds" },
  { to: "/office/courses/new", label: "New course" },
  { to: "/office/newsletters", label: "Newsletters" },
  { to: "/office/handbook", label: "Handbook" },
  { to: "/office/reports", label: "Figures" },
  { to: "/office/house", label: "House" },
];

export const COACH_MENU: MenuEntry[] = [
  { to: "/coach", label: "My day" },
  { to: "/coach/lessons", label: "Lessons" },
  { to: "/coach/profile", label: "My profile" },
  { to: "/desk", label: "Front desk" },
];
