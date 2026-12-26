import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { createBrowserRouter, Link, Navigate } from "react-router";
import { RouterProvider } from "react-router/dom";

import { today } from "./api";
import { DayPage } from "./day/DayPage";

const queryClient = new QueryClient({
  defaultOptions: { queries: { staleTime: 60_000, retry: 1 } },
});

function NotFound() {
  return (
    <main>
      <h1>This page isn't on the chart</h1>
      <Link to="/">Back to today</Link>
    </main>
  );
}

function Broken() {
  return (
    <main>
      <h1>Something went wrong on this page</h1>
      <a href="/">Back to today</a>
    </main>
  );
}

const router = createBrowserRouter([
  {
    errorElement: <Broken />,
    children: [
      { path: "/", element: <Navigate to={`/days/${today()}`} replace /> },
      { path: "/days/:day", element: <DayPage /> },
      { path: "*", element: <NotFound /> },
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
