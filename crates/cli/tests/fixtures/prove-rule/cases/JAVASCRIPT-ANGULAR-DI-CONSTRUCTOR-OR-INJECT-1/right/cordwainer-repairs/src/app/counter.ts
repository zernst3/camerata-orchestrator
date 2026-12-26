import { CurrencyPipe } from "@angular/common";
import { HttpClient, httpResource, provideHttpClient } from "@angular/common/http";
import {
  type ApplicationConfig,
  Component,
  computed,
  inject,
  Injectable,
  InjectionToken,
  input,
  signal,
} from "@angular/core";
import { FormControl, FormGroup, ReactiveFormsModule, Validators } from "@angular/forms";
import { firstValueFrom } from "rxjs";

/** The counter of a shoe repair shop: customers put repairs into a bag and hand the bag in. */

type Repair = { id: string; name: string; pence: number; days: number };
type BagLine = { repair: Repair; pairs: number; note: string };

/** Counts working days: the workshop is closed on Sundays. */
class WorkshopCalendar {
  constructor(private readonly closedOn: readonly number[]) {}

  readyOn(from: Date, workingDays: number): Date {
    const day = new Date(from);
    let left = workingDays;
    while (left > 0) {
      day.setDate(day.getDate() + 1);
      if (!this.closedOn.includes(day.getDay())) {
        left -= 1;
      }
    }
    return day;
  }
}

const CALENDAR = new InjectionToken<WorkshopCalendar>("calendar of the workshop");

@Injectable({ providedIn: "root" })
export class RepairBag {
  private readonly http = inject(HttpClient);
  private readonly inside = signal<readonly BagLine[]>([]);

  readonly lines = this.inside.asReadonly();
  readonly pairs = computed(() => this.inside().reduce((sum, line) => sum + line.pairs, 0));
  readonly days = computed(() => Math.max(0, ...this.inside().map((line) => line.repair.days)));
  readonly pence = computed(() =>
    this.inside().reduce((sum, line) => sum + line.pairs * line.repair.pence, 0),
  );

  add(repair: Repair, pairs: number, note: string) {
    this.inside.update((lines) => [...lines, { repair, pairs, note }]);
  }

  remove(line: BagLine) {
    this.inside.update((lines) => lines.filter((other) => other !== line));
  }

  /** The shop works out the price itself. The sum on the page is only shown. */
  async handIn(): Promise<string> {
    const sent = this.inside();
    const lines = sent.map(({ repair, pairs, note }) => ({
      repairId: repair.id,
      pairs,
      note,
    }));
    const { number } = await firstValueFrom(
      this.http.post<{ number: string }>("/api/tickets", { lines }),
    );
    this.inside.update((lines) => lines.filter((line) => !sent.includes(line)));
    return number;
  }
}

@Component({
  selector: "app-repair-row",
  imports: [CurrencyPipe, ReactiveFormsModule],
  template: `
    <form [formGroup]="form" (ngSubmit)="add()">
      <h3>{{ repair().name }}</h3>
      <p>{{ repair().pence / 100 | currency: "GBP" }} a pair, {{ repair().days }} working days</p>
      <label>Pairs <input type="number" min="1" max="10" formControlName="pairs" /></label>
      <label>Note <input maxlength="200" formControlName="note" /></label>
      <button type="submit" [disabled]="form.invalid">Put into the bag</button>
    </form>
  `,
})
export class RepairRow {
  private readonly bag = inject(RepairBag);

  readonly repair = input.required<Repair>();

  protected readonly form = new FormGroup({
    pairs: new FormControl(1, {
      nonNullable: true,
      validators: [Validators.required, Validators.min(1), Validators.max(10)],
    }),
    note: new FormControl("", { nonNullable: true, validators: [Validators.maxLength(200)] }),
  });

  protected add() {
    const { pairs, note } = this.form.getRawValue();
    this.bag.add(this.repair(), pairs, note.trim());
    this.form.reset();
  }
}

@Component({
  selector: "app-bag-panel",
  imports: [CurrencyPipe],
  template: `
    <aside aria-label="Your bag">
      <h2>{{ bag.pairs() }} {{ bag.pairs() === 1 ? "pair" : "pairs" }} in the bag</h2>
      <ul>
        @for (line of bag.lines(); track line) {
          <li>
            {{ line.pairs }} × {{ line.repair.name }}
            <button type="button" [disabled]="sending()" (click)="bag.remove(line)">
              Take out
            </button>
          </li>
        }
      </ul>
      @if (bag.pairs() > 0) {
        <p>{{ bag.pence() / 100 | currency: "GBP" }}, ready on {{ readyOn() }}</p>
        <button type="button" [disabled]="sending()" (click)="handIn()">Hand in</button>
      }
      @if (message()) {
        <p role="status">{{ message() }}</p>
      }
    </aside>
  `,
})
export class BagPanel {
  protected readonly bag = inject(RepairBag);
  private readonly calendar = inject(CALENDAR);

  protected readonly sending = signal(false);
  protected readonly message = signal("");
  protected readonly readyOn = computed(() =>
    this.calendar
      .readyOn(new Date(), this.bag.days())
      .toLocaleDateString("en-GB", { weekday: "long", day: "numeric", month: "long" }),
  );

  protected async handIn() {
    this.sending.set(true);
    try {
      this.message.set(`Your ticket is number ${await this.bag.handIn()}.`);
    } catch {
      this.message.set("The bag was not handed in. Please try again.");
    } finally {
      this.sending.set(false);
    }
  }
}

@Component({
  selector: "app-counter",
  imports: [RepairRow, BagPanel],
  template: `
    <h1>What needs mending?</h1>
    <app-bag-panel />
    @if (repairs.error()) {
      <p role="alert">The list of repairs could not be loaded. Please reload the page.</p>
    } @else if (repairs.hasValue()) {
      @for (repair of repairs.value(); track repair.id) {
        <app-repair-row [repair]="repair" />
      }
    }
  `,
})
export class Counter {
  protected readonly repairs = httpResource<Repair[]>(() => "/api/repairs");
}

export const appConfig: ApplicationConfig = {
  providers: [
    provideHttpClient(),
    { provide: CALENDAR, useFactory: () => new WorkshopCalendar([0]) },
  ],
};
