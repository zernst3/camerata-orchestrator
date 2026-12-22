import { Component, inject, type OnInit } from "@angular/core";
import { Router, type Routes } from "@angular/router";
import { Session } from "./session";

@Component({ selector: "app-invoices", template: `<h1>Invoices</h1>` })
export class InvoicesPage implements OnInit {
  private readonly session = inject(Session);
  private readonly router = inject(Router);

  ngOnInit() {
    if (!this.session.isSignedIn()) {
      this.router.navigate(["/sign-in"]);
    }
  }
}

export const routes: Routes = [{ path: "invoices", component: InvoicesPage }];
