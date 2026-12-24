import { HttpClient } from "@angular/common/http";
import { ChangeDetectionStrategy, Component, inject, type OnInit } from "@angular/core";

type Order = { id: string; total: number };

@Component({
  selector: "app-orders",
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    @if (loading) {
      <p>Loading your orders</p>
    } @else {
      <p>{{ count }} orders</p>
    }
  `,
})
export class Orders implements OnInit {
  private readonly http = inject(HttpClient);
  protected loading = true;
  protected count = 0;

  ngOnInit() {
    this.http.get<Order[]>("/api/orders").subscribe((orders) => {
      this.count = orders.length;
      this.loading = false;
    });
  }
}
