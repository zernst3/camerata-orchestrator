// src/app/cart.ts
import { Injectable, signal } from "@angular/core";

@Injectable({ providedIn: "root" })
export class Cart {
  private readonly ids = signal<string[]>([]);
  readonly productIds = this.ids.asReadonly();

  add(productId: string) {
    this.ids.update((ids) => [...ids, productId]);
  }
}

// src/app/header.ts
import { Component, inject } from "@angular/core";
import { Cart } from "./cart";

@Component({
  selector: "app-header",
  template: `<a href="/cart">Cart ({{ cart.productIds().length }})</a>`,
})
export class Header {
  protected readonly cart = inject(Cart);
}

// src/app/add-to-cart.ts
import { Component, inject, input } from "@angular/core";
import { Cart } from "./cart";

@Component({
  selector: "app-add-to-cart",
  template: `<button (click)="cart.add(productId())">Add to cart</button>`,
})
export class AddToCart {
  readonly productId = input.required<string>();
  protected readonly cart: Cart = inject(Cart);
}
