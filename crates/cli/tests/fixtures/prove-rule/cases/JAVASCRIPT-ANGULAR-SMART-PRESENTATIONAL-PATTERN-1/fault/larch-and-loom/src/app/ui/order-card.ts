import { Component, computed, inject, input, output } from '@angular/core';
import { Router } from '@angular/router';

import { Order, OrderService } from '../orders/order.service';

/** The address as it goes on the parcel, with a way to the page of the customer. */
@Component({
  selector: 'app-order-address',
  template: `
    <address>
      {{ order().customer }}<br />
      {{ order().street }}<br />
      {{ order().town }}
    </address>
    <button type="button" class="link" (click)="showCustomer()">All orders of this customer</button>
  `,
  styles: `
    .link {
      background: none;
      border: 0;
      text-decoration: underline;
    }
  `,
})
export class OrderAddress {
  private readonly router = inject(Router);

  readonly order = input.required<Order>();

  protected showCustomer(): void {
    void this.router.navigate(['/customers', this.order().customerId]);
  }
}

/** One order with its yarns. */
@Component({
  selector: 'app-order-card',
  imports: [OrderAddress],
  template: `
    <article>
      <h3>{{ order().number }}</h3>
      <app-order-address [order]="order()" />
      <ul>
        @for (line of order().lines; track $index) {
          <li>{{ line.skeins }} × {{ line.yarn }}, {{ line.colour }}</li>
        }
      </ul>
      @if (order().note) {
        <blockquote>{{ order().note }}</blockquote>
      }
      <footer>
        <span>{{ skeins() }} skeins</span>
        <button type="button" (click)="pack()">Packed</button>
      </footer>
    </article>
  `,
  styles: `
    article {
      border: 1px solid #d8cfc0;
      padding: 1rem;
    }
    footer {
      display: flex;
      justify-content: space-between;
    }
  `,
})
export class OrderCard {
  private readonly service = inject(OrderService);

  readonly order = input.required<Order>();
  readonly packed = output<Order>();
  readonly failed = output();

  protected readonly skeins = computed(() =>
    this.order().lines.reduce((sum, line) => sum + line.skeins, 0),
  );

  protected pack(): void {
    this.service.markPacked(this.order().id).subscribe({
      next: (order) => this.packed.emit(order),
      error: () => this.failed.emit(),
    });
  }
}
