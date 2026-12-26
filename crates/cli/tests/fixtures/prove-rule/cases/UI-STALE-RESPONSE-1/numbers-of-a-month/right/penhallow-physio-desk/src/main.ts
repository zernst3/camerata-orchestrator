import { provideHttpClient } from "@angular/common/http";
import { bootstrapApplication } from "@angular/platform-browser";

import { FrontDesk } from "./front-desk";

bootstrapApplication(FrontDesk, { providers: [provideHttpClient()] }).catch(() => {
  document.body.textContent = "The front desk could not be started. Please load the page again.";
});
