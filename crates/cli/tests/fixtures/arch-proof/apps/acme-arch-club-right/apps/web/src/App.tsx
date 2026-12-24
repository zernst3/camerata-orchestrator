import { Route, Routes } from "react-router-dom";
import { AccountFrame, Frame, OnlyFor } from "./components/Frame";
import { About } from "./pages/About";
import { BookingThanks } from "./pages/BookingThanks";
import { CalendarPage } from "./pages/CalendarPage";
import { CoachPage } from "./pages/CoachPage";
import { Coaches } from "./pages/Coaches";
import { CoursePage } from "./pages/CoursePage";
import { Courses } from "./pages/Courses";
import { Courts } from "./pages/Courts";
import { Family } from "./pages/Family";
import { Forgot, Reset } from "./pages/Passwords";
import { Gifts } from "./pages/Gifts";
import { Handbook } from "./pages/Handbook";
import { Home } from "./pages/Home";
import { InvoicePage } from "./pages/InvoicePage";
import { Invoices } from "./pages/Invoices";
import { Join } from "./pages/Join";
import { LiveScores } from "./pages/LiveScores";
import { Login } from "./pages/Login";
import { Messages } from "./pages/Messages";
import { MyBookings } from "./pages/MyBookings";
import { Papers } from "./pages/Papers";
import { Partners } from "./pages/Partners";
import { Passes } from "./pages/Passes";
import { Desk } from "./pages/coach/Desk";
import { Lessons } from "./pages/coach/Lessons";
import { MyDay } from "./pages/coach/MyDay";
import { Profile } from "./pages/coach/Profile";
import { CourseEditor } from "./pages/office/CourseEditor";
import { HandbookEditor } from "./pages/office/HandbookEditor";
import { House } from "./pages/office/House";
import { MemberPage } from "./pages/office/MemberPage";
import { Members } from "./pages/office/Members";
import { Newsletters } from "./pages/office/Newsletters";
import { OfficeInvoices } from "./pages/office/OfficeInvoices";
import { Refunds } from "./pages/office/Refunds";
import { Reports } from "./pages/office/Reports";
import { Today } from "./pages/office/Today";

export function App() {
  return (
    <Routes>
      <Route path="/login" element={<Login />} />
      <Route path="/join" element={<Join />} />
      <Route path="/forgot" element={<Forgot />} />
      <Route path="/reset" element={<Reset />} />

      <Route element={<Frame />}>
        <Route path="/" element={<Home />} />
        <Route path="/courses" element={<Courses />} />
        <Route path="/courses/:id" element={<CoursePage />} />
        <Route path="/courts" element={<Courts />} />
        <Route path="/coaches" element={<Coaches />} />
        <Route path="/coaches/:id" element={<CoachPage />} />
        <Route path="/scores" element={<LiveScores />} />
        <Route path="/messages" element={<Messages />} />
        <Route path="/messages/:id" element={<Messages />} />
        <Route path="/papers" element={<Papers />} />
        <Route path="/handbook" element={<Handbook />} />
        <Route path="/handbook/:slug" element={<Handbook />} />
        <Route path="/gifts" element={<Gifts />} />
        <Route path="/bookings/:id/thanks" element={<BookingThanks />} />

        <Route path="/account" element={<AccountFrame />}>
          <Route index element={<About />} />
          <Route path="bookings" element={<MyBookings />} />
          <Route path="passes" element={<Passes />} />
          <Route path="invoices" element={<Invoices />} />
          <Route path="invoices/:id" element={<InvoicePage />} />
          <Route path="family" element={<Family />} />
          <Route path="gifts" element={<Gifts />} />
          <Route path="calendar" element={<CalendarPage />} />
          <Route path="partners" element={<Partners />} />
        </Route>

        <Route element={<OnlyFor roles={["coach", "office"]} />}>
          <Route path="/desk" element={<Desk />} />
          <Route path="/office/courses/new" element={<CourseEditor />} />
        </Route>

        <Route element={<OnlyFor roles={["coach"]} />}>
          <Route path="/coach" element={<MyDay />} />
          <Route path="/coach/lessons" element={<Lessons />} />
          <Route path="/coach/profile" element={<Profile />} />
        </Route>

        <Route element={<OnlyFor roles={["office"]} />}>
          <Route path="/office" element={<Today />} />
          <Route path="/office/members" element={<Members />} />
          <Route path="/office/members/:id" element={<MemberPage />} />
          <Route path="/office/invoices" element={<OfficeInvoices />} />
          <Route path="/office/refunds" element={<Refunds />} />
          <Route path="/office/newsletters" element={<Newsletters />} />
          <Route path="/office/handbook" element={<HandbookEditor />} />
          <Route path="/office/reports" element={<Reports />} />
          <Route path="/office/house" element={<House />} />
        </Route>
      </Route>
    </Routes>
  );
}
