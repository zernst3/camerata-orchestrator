import { inject } from "@angular/core";
import { type CanActivateFn, Router, type Routes } from "@angular/router";
import { InvoicesPage } from "./invoices-page";
import { Session } from "./session";

// The server checks the session again for every request behind this route.
const signedIn: CanActivateFn = () =>
  inject(Session).isSignedIn() || inject(Router).createUrlTree(["/sign-in"]);

export const routes: Routes = [
  { path: "invoices", component: InvoicesPage, canActivate: [signedIn] },
];
