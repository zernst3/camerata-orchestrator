import { Component, inject } from "@angular/core";
import { Permissions } from "../permissions";

@Component({
  selector: "app-billing",
  template: `
    <h1>Billing</h1>
    @if (permissions.has("invoices.cancel")) {
      <button type="button" (click)="cancel()">Cancel the invoice</button>
    }
  `,
})
export class BillingPage {
  protected readonly permissions = inject(Permissions);

  protected cancel() {
    this.permissions.request("invoices.cancel");
  }
}
