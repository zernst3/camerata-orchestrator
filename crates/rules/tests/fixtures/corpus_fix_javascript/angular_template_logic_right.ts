import { Component, input } from "@angular/core";

type Order = { paid: boolean; total: number; country: string; lines: { price: number }[] };

@Component({
  selector: "app-order",
  template: `
    @if (order().total > 0) {
      <p>{{ order().paid ? "Paid" : "Open" }}</p>
    }
  `,
})
export class OrderSummary {
  readonly order = input.required<Order>();
}
