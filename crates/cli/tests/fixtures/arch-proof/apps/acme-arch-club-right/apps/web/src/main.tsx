import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { BrowserRouter } from "react-router-dom";
import { App } from "./App";
import { ErrorPage } from "./components/ErrorPage";
import "./style.css";

const root = document.getElementById("root");
if (root) {
  createRoot(root).render(
    <StrictMode>
      <ErrorPage>
        <BrowserRouter>
          <App />
        </BrowserRouter>
      </ErrorPage>
    </StrictMode>,
  );
}
