// src/main.tsx
import { createBrowserRouter } from "react-router-dom";
import Landing from "./pages/Landing";
import AdminReports from "./pages/AdminReports";

export const router = createBrowserRouter([
  { path: "/", element: <Landing /> },
  { path: "/admin/reports", element: <AdminReports /> },
]);

// src/pages/AdminReports.tsx
import * as XLSX from "xlsx";
import { BarChart, Bar } from "recharts";
