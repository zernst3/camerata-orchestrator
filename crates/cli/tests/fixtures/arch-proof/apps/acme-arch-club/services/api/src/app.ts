import cookieParser from "cookie-parser";
import express from "express";
import { one } from "./db.js";
import { onError } from "./middleware/errors.js";
import { ownPagesOnly } from "./middleware/own-pages.js";
import { nightRobot } from "./middleware/night-robot.js";
import { requireLogin } from "./middleware/session.js";
import { shopTicket } from "./middleware/shop-ticket.js";
import { authRoutes } from "./routes/auth.js";
import { bookingRoutes } from "./routes/bookings.js";
import { calendarRoutes } from "./routes/calendars.js";
import { checkinRoutes } from "./routes/checkin.js";
import { closingDayRoutes } from "./routes/closing-days.js";
import { coachDayRoutes } from "./routes/coach-day.js";
import { coachRoutes } from "./routes/coaches.js";
import { courseRoutes } from "./routes/courses.js";
import { courtRoutes } from "./routes/courts.js";
import { deskRoutes } from "./routes/desk.js";
import { documentRoutes } from "./routes/documents.js";
import { exportRoutes } from "./routes/exports.js";
import { familyRoutes } from "./routes/families.js";
import { giftEventRoutes } from "./routes/gift-events.js";
import { giftRoutes } from "./routes/gifts.js";
import { handbookRoutes } from "./routes/handbook.js";
import { handoutRoutes } from "./routes/handouts.js";
import { invoiceRoutes } from "./routes/invoices.js";
import { lessonRoutes } from "./routes/lessons.js";
import { linkRoutes } from "./routes/links.js";
import { liveRoutes } from "./routes/live.js";
import { meRoutes } from "./routes/me.js";
import { memberRoutes } from "./routes/members.js";
import { messageRoutes } from "./routes/messages.js";
import { officeRoutes } from "./routes/office.js";
import { partnerRoutes } from "./routes/partners.js";
import { passRoutes } from "./routes/passes.js";
import { paymentEventRoutes, paymentRoutes } from "./routes/payments.js";
import { portraitRoutes } from "./routes/portraits.js";
import { printRoutes } from "./routes/print.js";
import { racketRoutes } from "./routes/rackets.js";
import { reportRoutes } from "./routes/reports.js";
import { scoreRoutes } from "./routes/scores.js";
import { searchRoutes } from "./routes/search.js";
import { peopleRoutes } from "./routes/v1/people.js";

export const app = express();

app.disable("x-powered-by");
app.set("trust proxy", 1);
app.use(cookieParser());
app.use(nightRobot);

app.get("/api/health", async (_req, res) => {
  await one("select 1");
  res.json({ ok: true });
});

// Paylane signs what it sends, and the signature covers the raw text. So this stands above the
// line that reads JSON.
app.use("/api/events/paylane", paymentEventRoutes);
app.use("/api/events/gifts", giftEventRoutes);

// People are known by a cookie, so whatever changes something has to come from the club's own pages.
app.use("/api", ownPagesOnly);

app.use(express.json({ limit: "300kb" }));

// Open to everybody.
app.use("/api/auth", authRoutes);
app.use("/api/search", searchRoutes);

// Everything below this line needs a login.
app.use("/api", requireLogin);

app.use("/api/me/portrait", portraitRoutes);
app.use("/api/me/calendar", calendarRoutes);
app.use("/api/me/partners", partnerRoutes);
app.use("/api/me", meRoutes);
app.use("/api/courses", courseRoutes);
app.use("/api/bookings", bookingRoutes);
app.use("/api/passes", passRoutes);
app.use("/api/payments", paymentRoutes);
app.use("/api/invoices", invoiceRoutes);
app.use("/api/gifts", giftRoutes);
app.use("/api/family", familyRoutes);
app.use("/api/lessons", lessonRoutes);
app.use("/api/courts", courtRoutes);
app.use("/api/coaches", coachRoutes);
app.use("/api/messages", messageRoutes);
app.use("/api/links", linkRoutes);
app.use("/api/live", liveRoutes);
app.use("/api/handbook", handbookRoutes);
app.use("/api/papers", documentRoutes);
app.use("/api/handouts", handoutRoutes);
app.use("/api/rackets", shopTicket, racketRoutes);

app.use("/api/today", coachDayRoutes);
app.use("/api/checkin", checkinRoutes);
app.use("/api/desk", deskRoutes);
app.use("/api/scores", scoreRoutes);
app.use("/api/print", printRoutes);

app.use("/api/closing-days", closingDayRoutes);
app.use("/api/members", memberRoutes);
app.use("/api/v1/people", peopleRoutes);
app.use("/api/office", officeRoutes);
app.use("/api/reports", reportRoutes);
app.use("/api/exports", exportRoutes);

app.use("/api", (_req, res) => {
  res.status(404).json({ error: "There is nothing at this address." });
});
app.use(onError);
