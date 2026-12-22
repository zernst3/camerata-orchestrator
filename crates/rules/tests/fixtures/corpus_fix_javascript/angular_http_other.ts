import { HttpClient } from "@angular/common/http";
import { Component, inject } from "@angular/core";
import { toSignal } from "@angular/core/rxjs-interop";

type Order = { id: string; total: number };

@Component({ selector: "app-orders", template: `<p>{{ orders()?.length }}</p>` })
export class Orders {
  private readonly http = inject(HttpClient);
  protected readonly orders = toSignal(this.http.get<Order[]>("/api/orders"));
}
