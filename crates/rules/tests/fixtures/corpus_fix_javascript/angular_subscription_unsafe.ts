import { Component, inject, signal } from "@angular/core";
import { PriceFeed } from "./price-feed";

@Component({
  selector: "app-price",
  template: `<p>{{ price() }}</p>`,
})
export class Price {
  readonly price = signal(0);
  private readonly feed = inject(PriceFeed);

  constructor() {
    this.feed.prices$.subscribe((p) => this.price.set(p));
  }
}
