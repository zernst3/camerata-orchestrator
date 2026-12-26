import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { RotaPage } from "./RotaPage";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <RotaPage />
  </StrictMode>,
);
