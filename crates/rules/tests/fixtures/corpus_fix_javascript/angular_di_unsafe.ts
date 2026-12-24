import { Component } from "@angular/core";
import { bootstrapApplication } from "@angular/platform-browser";
import { PriceClient } from "./price-client";

@Component({ selector: "app-root", template: `<p>{{ prices.currency }}</p>` })
export class App {
  protected readonly prices = new PriceClient("EUR");
}

bootstrapApplication(App);
