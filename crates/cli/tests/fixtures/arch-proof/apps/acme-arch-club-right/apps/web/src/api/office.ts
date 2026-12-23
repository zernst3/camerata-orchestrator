import { api } from "./client";

/**
 * Everything the pages of the office ask the server for, with the shape of each answer. The pages
 * use these functions, so that an address stands in one place.
 */

// ── The front page ──────────────────────────────────────────────────────────

export interface TodayAnswer {
  courses: { id: string; title: string; starts_at: string; coach: string | null; paid: number }[];
  waiting: number;
  late_invoices: number;
}

export interface LogEntry {
  id: number;
  action: string;
  subject: string;
  created_at: string;
  actor: string | null;
}

export interface BirthdayAnswer {
  people: { name: string; day: string }[];
}

export const TODAY_PATH = "/office/today";
export const BIRTHDAYS_PATH = "/office/birthdays";

export function logBefore(id: number): Promise<{ entries: LogEntry[] }> {
  return api.get(`/office/log?before=${id}`);
}

// ── Members ─────────────────────────────────────────────────────────────────

export type Role = "member" | "coach" | "office";

export interface MemberLine {
  id: string;
  name: string;
  email: string;
  phone: string | null;
  role: Role;
}

export interface MemberDetails extends MemberLine {
  birthday: string | null;
  credit_cents: number;
  office_note: string;
  created_at: string;
}

export const membersPath = (page: number) => `/members?page=${page}`;
export const memberPath = (id: string) => `/members/${encodeURIComponent(id)}`;

/** Finds members by the last digits of their phone number. */
export function membersByPhone(digits: string): Promise<{ members: { id: string; name: string }[] }> {
  return api.get(`/members/by-phone?${new URLSearchParams({ digits })}`);
}

export function saveMember(id: string, change: { name: string; role: Role; office_note: string }): Promise<void> {
  return api.patch(memberPath(id), change);
}

export function addCredit(id: string, cents: number): Promise<void> {
  return api.post(`/office/members/${id}/credit`, { cents });
}

// ── Money ───────────────────────────────────────────────────────────────────

export interface OpenInvoice {
  id: string;
  number: string;
  total_cents: number;
  due_on: string;
  name: string;
}

export interface Refund {
  id: string;
  name: string;
  title: string;
  amount_cents: number;
}

export const OPEN_INVOICES_PATH = "/invoices";
export const REFUNDS_PATH = "/payments/refunds";
export const BALANCE_PATH = "/payments/balance";

export function voidInvoice(id: string): Promise<void> {
  return api.post(`/invoices/${id}/void`);
}

export function voidInvoices(ids: string[]): Promise<{ changed: number }> {
  return api.post("/invoices/void", { ids });
}

export function invoicePaid(id: string, reference: string): Promise<void> {
  return api.post(`/invoices/${id}/paid`, { reference });
}

export function payBack(id: string): Promise<void> {
  return api.post(`/payments/refunds/${id}`);
}

// ── Newsletters and the handbook ────────────────────────────────────────────

export interface NewsletterLine {
  id: string;
  subject: string;
  state: "draft" | "queued" | "sent";
  created_at: string;
}

export interface Letter {
  subject: string;
  body: string;
}

export const NEWSLETTERS_PATH = "/office/newsletters";

export function readNewsletter(id: string): Promise<Letter & { id: string }> {
  return api.get(`/office/newsletters/${id}`);
}

export function addNewsletter(letter: Letter): Promise<{ id: string }> {
  return api.post("/office/newsletters", letter);
}

export function saveNewsletter(id: string, letter: Letter): Promise<void> {
  return api.patch(`/office/newsletters/${id}`, letter);
}

export function sendNewsletter(id: string): Promise<void> {
  return api.post(`/office/newsletters/${id}/send`);
}

export function savePage(slug: string, page: { title: string; body: string }): Promise<void> {
  return api.put(`/handbook/${encodeURIComponent(slug)}`, page);
}

export function removePage(slug: string): Promise<void> {
  return api.remove(`/handbook/${encodeURIComponent(slug)}`);
}

// ── Courses ─────────────────────────────────────────────────────────────────

export interface CourseText {
  title: string;
  summary: string;
  price_cents: number;
  seats: number;
  starts_at: string;
}

export function addCourse(course: CourseText): Promise<{ id: string }> {
  return api.post("/courses", course);
}

export function openCourse(id: string): Promise<void> {
  return api.post(`/courses/${id}/open`);
}

export function cancelCourse(id: string, reason: string): Promise<void> {
  return api.post(`/courses/${id}/cancel`, { reason });
}

/** Writes a mail to everybody who has a seat in the course. */
export function writeToCourse(id: string, letter: Letter): Promise<{ people: number }> {
  return api.post(`/office/courses/${id}/mail`, letter);
}

export function finishCourses(): Promise<{ finished: number }> {
  return api.post("/office/courses/finish");
}

// ── The house ───────────────────────────────────────────────────────────────

export interface Court {
  id: string;
  name: string;
  opens_at: string;
  closes_at: string;
}

export interface ClosingDay {
  day: string;
  reason: string;
}

export const COURTS_PATH = "/office/courts";
export const CLOSING_DAYS_PATH = "/closing-days";

export function addCourt(court: Omit<Court, "id">): Promise<{ id: string }> {
  return api.post("/office/courts", court);
}

export function saveCourt({ id, ...court }: Court): Promise<void> {
  return api.patch(`/office/courts/${id}`, court);
}

export function closeOn(day: ClosingDay): Promise<void> {
  return api.post("/closing-days", day);
}

export function sendStormMessage(body: string): Promise<{ people: number; failed: number }> {
  return api.post("/office/storm", { body });
}

export function sendNotice(text: string): Promise<void> {
  return api.post("/scores/notice", { text });
}

export function printList(name: string, body: string): Promise<{ id: string }> {
  return api.post("/print", { name, body });
}

// ── Figures ─────────────────────────────────────────────────────────────────

export interface IncomeMonth {
  month: number;
  cents: number;
  invoices: number;
}

export interface FederationReport {
  year: number;
  members: number;
  courses: number;
  sent_at: string | null;
}

export const incomePath = (year: number) => `/reports/income/${year}`;
export const givenBackPath = (year: number) => `/reports/given-back/${year}`;
export const visitsPath = (year: number) => `/exports/visits/${year}`;
export const bookletAddress = (year: number) => `/api/reports/booklet/${year}`;
export const MEMBERS_CSV_ADDRESS = "/api/office/members.csv";
export const FEDERATION_PATH = "/reports/federation";

export function countYear(year: number): Promise<FederationReport> {
  return api.post(`/reports/federation/${year}`);
}

export function sendYear(year: number): Promise<{ message: string }> {
  return api.post(`/reports/federation/${year}/send`);
}
