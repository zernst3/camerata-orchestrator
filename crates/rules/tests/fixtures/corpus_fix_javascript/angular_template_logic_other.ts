import { Component, input } from "@angular/core";

type Order = { paid: boolean; total: number; country: string; lines: { price: number }[] };

@Component({
  selector: "app-order",
  template: `
    @if (order().total > 0 && !order().paid && (order().country === "DE" || order().country === "FR")) {
      <p>{{ order().total > 100 ? (order().paid ? "Paid" : "Large") : order().paid ? "Paid" : "Open" }}</p>
    }
  `,
})
export class OrderSummary {
  readonly order = input.required<Order>();
}
