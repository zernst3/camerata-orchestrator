import { inject } from "@angular/core";
import { CanActivateFn, Router } from "@angular/router";
import { Permissions } from "../permissions";

export const billingGuard: CanActivateFn = () =>
  inject(Permissions).has("billing.read") || inject(Router).parseUrl("/sign-in");
