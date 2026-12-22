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
import { invoicesOf, readSession } from "../server/store";

export async function GET(request: Request): Promise<Response> {
  const session = await readSession(request.headers.get("cookie"));
  if (!session) return Response.json({ error: "sign in" }, { status: 401 });
  return Response.json(await invoicesOf(session.accountId));
}
