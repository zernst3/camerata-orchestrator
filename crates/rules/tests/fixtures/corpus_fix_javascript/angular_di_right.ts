import { Component, inject, InjectionToken } from "@angular/core";
import { bootstrapApplication } from "@angular/platform-browser";
import { PriceClient } from "./price-client";

const PRICES = new InjectionToken<PriceClient>("prices");

@Component({ selector: "app-root", template: `<p>{{ prices.currency }}</p>` })
export class App {
  protected readonly prices = inject(PRICES);
}

bootstrapApplication(App, {
  providers: [{ provide: PRICES, useFactory: () => new PriceClient("EUR") }],
});
