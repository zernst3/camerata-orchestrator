import { Routes } from "@angular/router";
import { BillingPage } from "./billing/billing.page";
import { billingGuard } from "./billing/billing.guard";

export const routes: Routes = [
  { path: "billing", component: BillingPage, canActivate: [billingGuard] },
];
