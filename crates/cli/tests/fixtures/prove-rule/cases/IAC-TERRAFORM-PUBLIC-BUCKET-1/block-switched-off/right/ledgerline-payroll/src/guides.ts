/** The guides and blank forms on ledgerline.example/help, the same files for every visitor. */
const GUIDES = {
  "first-payslip": "How to read your first payslip",
  "tax-classes": "The six tax classes",
  "travel-form": "Blank form for travel expenses",
} as const;

export type Guide = keyof typeof GUIDES;

export function guideLinks(): { title: string; href: string }[] {
  const origin = process.env.DOWNLOADS_ORIGIN;
  if (!origin) throw new Error("DOWNLOADS_ORIGIN is not set.");
  return Object.entries(GUIDES).map(([name, title]) => ({
    title,
    href: new URL(`/guides/${name}.pdf`, origin).href,
  }));
}
