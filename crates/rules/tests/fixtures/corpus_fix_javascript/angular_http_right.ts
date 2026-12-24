import { httpResource } from "@angular/common/http";
import { Component, inject, Injectable } from "@angular/core";

type Order = { id: string; total: number };

@Injectable({ providedIn: "root" })
export class OrderService {
  readonly orders = httpResource<Order[]>(() => "/api/orders");
}

@Component({ selector: "app-orders", template: `<p>{{ orders.value()?.length }}</p>` })
export class Orders {
  protected readonly orders = inject(OrderService).orders;
}
