import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { createBrowserRouter, Navigate } from "react-router";
import { RouterProvider } from "react-router/dom";

import { BookedPage, BookPage, PayPage } from "./pages/booking";
import {
  BrokenPage,
  ClassesPage,
  GettingHerePage,
  Layout,
  NotFoundPage,
  VouchersPage,
} from "./pages/studio";

const queryClient = new QueryClient({
  defaultOptions: { queries: { staleTime: 30_000, retry: 1 } },
});

const router = createBrowserRouter([
  {
    element: <Layout />,
    errorElement: <BrokenPage />,
    children: [
      { path: "/", element: <ClassesPage /> },
      { path: "/classes/:classId/book", element: <BookPage /> },
      { path: "/bookings/:bookingId/pay", element: <PayPage /> },
      { path: "/bookings/:bookingId/booked", element: <BookedPage /> },
      { path: "/vouchers", element: <VouchersPage /> },
      // The address on the printed cards of last winter.
      { path: "/gifts", element: <Navigate to="/vouchers" replace /> },
      { path: "/getting-here", element: <GettingHerePage /> },
      { path: "*", element: <NotFoundPage /> },
    ],
  },
]);

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>
  </StrictMode>,
);
