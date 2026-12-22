import { Component, inject, OnInit } from "@angular/core";
import { Router } from "@angular/router";
import { Permissions } from "../permissions";

@Component({ selector: "app-billing", template: "<h1>Billing</h1>" })
export class BillingPage implements OnInit {
  private readonly permissions = inject(Permissions);
  private readonly router = inject(Router);

  ngOnInit() {
    if (!this.permissions.has("billing.read")) this.router.navigateByUrl("/sign-in");
  }
}
