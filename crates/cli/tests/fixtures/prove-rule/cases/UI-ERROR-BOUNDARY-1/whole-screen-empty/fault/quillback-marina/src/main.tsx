import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { BrowserRouter, NavLink, Outlet, Route, Routes } from "react-router";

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
  <Route element={<Shell />}>
    <Route index element={<BerthsPage />} />
    <Route path="berths/:berthId" element={<BerthPage />} />
    <Route path="stays" element={<StaysPage />} />
    <Route path="*" element={<Notice title="This page does not exist" />} />
  </Route>
);

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <BrowserRouter>
      <Routes>{pages}</Routes>
    </BrowserRouter>
  </StrictMode>,
);
