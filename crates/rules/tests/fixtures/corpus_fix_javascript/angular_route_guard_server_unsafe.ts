// src/app/app.routes.ts
import { inject } from "@angular/core";
import { type CanActivateFn, Router, type Routes } from "@angular/router";
import { InvoicesPage } from "./invoices-page";
import { Session } from "./session";

const signedIn: CanActivateFn = () =>
  inject(Session).isSignedIn() || inject(Router).createUrlTree(["/sign-in"]);

export const routes: Routes = [
  { path: "invoices", component: InvoicesPage, canActivate: [signedIn] },
];

// api/invoices.ts
import { everyInvoice } from "../server/store";

export async function GET(): Promise<Response> {
  return Response.json(await everyInvoice());
}
