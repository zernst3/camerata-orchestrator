import { Navigate, Route, Routes, useLocation } from "react-router-dom";
import { ErrorBoundary } from "./components/ErrorBoundary";
import { Nav } from "./components/Nav";
import { useSession } from "./session";
import { Admin } from "./pages/Admin";
import { CustomerProfile } from "./pages/CustomerProfile";
import { Customers } from "./pages/Customers";
import { Dashboard } from "./pages/Dashboard";
import { InvoiceEditor } from "./pages/InvoiceEditor";
import { InvoicePage } from "./pages/Invoice";
import { Login } from "./pages/Login";
import { NewTicketPage } from "./pages/NewTicket";
import { Reports } from "./pages/Reports";
import { Signup } from "./pages/Signup";
import { TicketDetail } from "./pages/TicketDetail";
import { Tickets } from "./pages/Tickets";

export function App() {
  const { user, loading } = useSession();
  const location = useLocation();
  if (loading) return <p>Loading</p>;
  if (!user) {
    return (
      <Routes>
        <Route path="/signup" element={<Signup />} />
        <Route path="*" element={<Login />} />
      </Routes>
    );
  }
  return (
    <div className="layout">
      <Nav />
      <main>
        {/* A page that fails shows its message under the menu; moving to another page starts it again. */}
        <ErrorBoundary key={location.pathname}>
          <Routes>
            <Route path="/" element={<Dashboard />} />
            <Route path="/tickets" element={<Tickets />} />
            <Route path="/tickets/new" element={<NewTicketPage />} />
            <Route path="/tickets/:id" element={<TicketDetail />} />
            <Route path="/customers" element={<Customers />} />
            <Route path="/customers/:id" element={<CustomerProfile />} />
            <Route path="/invoices/:id" element={<InvoicePage />} />
            <Route path="/invoices/:id/edit" element={<InvoiceEditor />} />
            <Route path="/reports" element={<Reports />} />
            <Route path="/admin" element={<Admin />} />
            <Route path="*" element={<Navigate to="/" replace />} />
          </Routes>
        </ErrorBoundary>
      </main>
    </div>
  );
}
