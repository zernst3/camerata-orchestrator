import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { createBrowserRouter, createRoutesFromElements, NavLink, Outlet, Route, RouterProvider } from "react-router";

import { BerthPage, BerthsPage, Notice, StaysPage } from "./pages";

function Shell() {
  return (
    <>
      <header>
        <strong>Quillback Marina</strong>
        <nav aria-label="Main">
          <NavLink to="/" end>
            Berths
          </NavLink>
          <NavLink to="/stays">My stays</NavLink>
        </nav>
      </header>
      <main>
        <Outlet />
      </main>
      <footer>Harbour office: VHF channel 80, every day from 7 to 21</footer>
    </>
  );
}

const pages = (
  <Route
    element={<Shell />}
    errorElement={
      <Notice title="This page could not be shown">
        <p>Something went wrong on our side. Your stays are not affected.</p>
        <button type="button" onClick={() => window.location.reload()}>
          Try again
        </button>
      </Notice>
    }
  >
    <Route index element={<BerthsPage />} />
    <Route path="berths/:berthId" element={<BerthPage />} />
    <Route path="stays" element={<StaysPage />} />
    <Route path="*" element={<Notice title="This page does not exist" />} />
  </Route>
);

const router = createBrowserRouter(createRoutesFromElements(pages));

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <RouterProvider router={router} />
  </StrictMode>,
);
