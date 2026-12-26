import { Component, computed, inject, signal } from '@angular/core';

import { OrderCard } from '../ui/order-card';
import { TrackingForm } from '../ui/tracking-form';
import { Order, OrderService } from './order.service';

@Component({
  selector: 'app-orders-page',
  imports: [OrderCard, TrackingForm],
  template: `
    <h1>Orders to send</h1>
    <p>{{ toPack().length }} to pack, {{ toSend().length }} to hand over</p>

    @if (problem(); as text) {
      <p role="alert">{{ text }}</p>
    }

    <section>
      <h2>To pack</h2>
      @for (order of toPack(); track order.id) {
        <app-order-card [order]="order" (packed)="pack($event)" />
      }
    </section>

    <section>
      <h2>To hand over</h2>
      @for (order of toSend(); track order.id) {
        <app-tracking-form
          [orderNumber]="order.number"
          [busy]="busy() === order.id"
          (sent)="send(order, $event)"
        />
      }
    </section>
  `,
})
export class OrdersPage {
  private readonly service = inject(OrderService);
  private readonly orders = signal<Order[]>([]);

  protected readonly problem = signal('');
  /** The order whose tracking code is being saved. */
  protected readonly busy = signal<string | null>(null);
  protected readonly toPack = computed(() => this.orders().filter((o) => o.state === 'paid'));
  protected readonly toSend = computed(() => this.orders().filter((o) => o.state === 'packed'));

  constructor() {
    this.service.open().subscribe({
      next: (orders) => this.orders.set(orders),
      error: () => this.problem.set('The orders could not be loaded.'),
    });
  }

  protected pack(order: Order): void {
    this.service.markPacked(order.id).subscribe({
      next: (saved) => this.replace(saved),
      error: () => this.failed(order),
    });
  }

  protected send(order: Order, trackingCode: string): void {
    this.busy.set(order.id);
    this.service.markSent(order.id, trackingCode).subscribe({
      next: (saved) => this.replace(saved),
      error: () => this.failed(order),
    });
  }

  protected replace(saved: Order): void {
    this.free(saved);
    this.problem.set('');
    this.orders.update((all) => all.map((order) => (order.id === saved.id ? saved : order)));
  }

  protected failed(order: Order): void {
    this.free(order);
    this.problem.set(`Order ${order.number} could not be saved. Please try again.`);
  }

  /** Another order may still be on its way. */
  private free(order: Order): void {
    this.busy.update((id) => (id === order.id ? null : id));
  }
}
