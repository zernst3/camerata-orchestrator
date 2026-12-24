import { HttpClient } from "@angular/common/http";
import { ChangeDetectionStrategy, Component, inject, type OnInit, signal } from "@angular/core";

type Order = { id: string; total: number };

@Component({
  selector: "app-orders",
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    @if (loading()) {
      <p>Loading your orders</p>
    } @else {
      <p>{{ count() }} orders</p>
    }
  `,
})
export class Orders implements OnInit {
  private readonly http = inject(HttpClient);
  protected readonly loading = signal(true);
  protected readonly count = signal(0);

  ngOnInit() {
    this.http.get<Order[]>("/api/orders").subscribe((orders) => {
      this.count.set(orders.length);
      this.loading.set(false);
    });
  }
}
