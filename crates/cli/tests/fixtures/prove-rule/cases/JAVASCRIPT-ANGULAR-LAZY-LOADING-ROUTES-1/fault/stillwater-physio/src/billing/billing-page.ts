import { CurrencyPipe } from "@angular/common";
import { HttpClient, httpResource } from "@angular/common/http";
import { Component, computed, inject, signal } from "@angular/core";
import { firstValueFrom } from "rxjs";

type Invoice = {
  id: string;
  number: string;
  patient: string;
  cents: number;
  dueOn: string;
  state: "open" | "overdue" | "paid";
};
type Filter = "all" | Invoice["state"];

/** The invoices of the last twelve months, with reminders for the ones that are overdue. */
@Component({
  selector: "app-billing-page",
  imports: [CurrencyPipe],
  template: `
    <h1>Billing</h1>
    @if (invoices.hasValue()) {
      <p>{{ openCents() / 100 | currency: "EUR" }} still to come in.</p>
    }
    <div role="group" aria-label="Show">
      @for (name of filters; track name) {
        <button type="button" [attr.aria-pressed]="name === filter()" (click)="filter.set(name)">
          {{ name }}
        </button>
      }
    </div>
    @if (message()) {
      <p role="status">{{ message() }}</p>
    }
    @if (invoices.error()) {
      <p role="alert">The invoices could not be loaded. Please reload the page.</p>
    }
    <table>
      <thead>
        <tr>
          <th scope="col">Number</th>
          <th scope="col">Patient</th>
          <th scope="col">Amount</th>
          <th scope="col">Due on</th>
          <th scope="col">State</th>
        </tr>
      </thead>
      <tbody>
        @for (invoice of shown(); track invoice.id) {
          <tr>
            <td>{{ invoice.number }}</td>
            <td>{{ invoice.patient }}</td>
            <td>{{ invoice.cents / 100 | currency: "EUR" }}</td>
            <td>{{ invoice.dueOn }}</td>
            <td>
              {{ invoice.state }}
              @if (invoice.state === "overdue") {
                <button type="button" [disabled]="sending()" (click)="remind(invoice)">
                  Send a reminder
                </button>
              }
            </td>
          </tr>
        }
      </tbody>
    </table>
  `,
})
export class BillingPage {
  private readonly http = inject(HttpClient);

  protected readonly filters: Filter[] = ["all", "open", "overdue", "paid"];
  protected readonly filter = signal<Filter>("all");
  protected readonly sending = signal(false);
  protected readonly message = signal("");
  protected readonly invoices = httpResource<Invoice[]>(() => "/api/invoices");

  private readonly list = computed(() => (this.invoices.hasValue() ? this.invoices.value() : []));
  protected readonly shown = computed(() =>
    this.list().filter((one) => this.filter() === "all" || one.state === this.filter()),
  );
  protected readonly openCents = computed(() =>
    this.list().reduce((sum, one) => (one.state === "paid" ? sum : sum + one.cents), 0),
  );

  protected async remind(invoice: Invoice) {
    this.sending.set(true);
    try {
      await firstValueFrom(this.http.post(`/api/invoices/${invoice.id}/reminders`, {}));
      this.message.set(`${invoice.patient} gets a reminder for ${invoice.number}.`);
    } catch {
      this.message.set(`The reminder for ${invoice.number} was not sent. Please try again.`);
    } finally {
      this.sending.set(false);
    }
  }
}
