import { Component, inject, OnDestroy, signal } from "@angular/core";
import { Subscription } from "rxjs";
import { PriceFeed } from "./price-feed";

@Component({
  selector: "app-price",
  template: `<p>{{ price() }}</p>`,
})
export class Price implements OnDestroy {
  readonly price = signal(0);
  private readonly feed = inject(PriceFeed);
  private readonly updates: Subscription = this.feed.prices$.subscribe((p) => this.price.set(p));

  ngOnDestroy() {
    this.updates.unsubscribe();
  }
}
