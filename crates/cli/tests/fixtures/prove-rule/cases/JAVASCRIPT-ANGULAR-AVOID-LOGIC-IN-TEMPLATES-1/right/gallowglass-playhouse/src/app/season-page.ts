import { AsyncPipe, CurrencyPipe, DatePipe } from "@angular/common";
import { HttpClient, httpResource } from "@angular/common/http";
import {
  Component,
  computed,
  inject,
  Injectable,
  input,
  linkedSignal,
  output,
  signal,
} from "@angular/core";
import { toObservable } from "@angular/core/rxjs-interop";
import { catchError, map, type Observable, of, shareReplay, switchMap } from "rxjs";

/** The season of the playhouse: every evening, who plays, and how many seats are left. */

type Stage = "main house" | "studio" | "courtyard";

type Evening = {
  id: string;
  playId: string;
  title: string;
  stage: Stage;
  curtainAt: string;
  pence: number;
  minutes: number;
  hasInterval: boolean;
};

type Seats = { free: number; wheelchair: number };
type Reservation = { eveningId: string; seats: number };

const FEW_SEATS = 12;
const MOST_SEATS = 8;

/** The cast is the same on every evening of a play, so it is asked for once. */
@Injectable({ providedIn: "root" })
export class CastList {
  private readonly http = inject(HttpClient);
  private readonly known = new Map<string, Observable<string>>();

  forPlay(playId: string): Observable<string> {
    let cast = this.known.get(playId);
    if (!cast) {
      cast = this.http.get<string[]>(`/api/plays/${playId}/cast`).pipe(
        map((names) => names.join(", ")),
        catchError(() => of("The cast will be announced")),
        shareReplay(1),
      );
      this.known.set(playId, cast);
    }
    return cast;
  }
}

@Component({
  selector: "app-evening-card",
  imports: [AsyncPipe, CurrencyPipe, DatePipe],
  template: `
    @let show = evening();
    <article [class.outside]="show.stage === 'courtyard'">
      <h3>{{ show.title }}</h3>
      <p class="cast">{{ castOf(show.playId) | async }}</p>
      <p>
        {{ show.curtainAt | date: "EEEE d MMMM, HH:mm" : "Europe/London" }}
      </p>
      <p>{{ show.stage }}{{ show.stage === "courtyard" ? ", bring a coat" : "" }}</p>
      <p>{{ length() }}</p>

      @if (seats$ | async; as seats) {
        <p [class.few]="seats.free > 0 && seats.free <= few">
          {{ seats.free === 0 ? "Sold out" : seats.free <= few ? "Last seats" : "Seats left" }}
          @if (seats.wheelchair > 0) {
            <span>with room for a wheelchair</span>
          }
        </p>
        <button type="button" [disabled]="seats.free === 0" (click)="chosen.emit(show)">
          Reserve from {{ show.pence / 100 | currency: "GBP" }}
        </button>
      } @else {
        <p>Ask at the box office for seats.</p>
      }
    </article>
  `,
})
export class EveningCard {
  private readonly http = inject(HttpClient);
  private readonly cast = inject(CastList);

  readonly evening = input.required<Evening>();
  readonly chosen = output<Evening>();

  protected readonly few = FEW_SEATS;
  protected readonly length = computed(() => {
    const { minutes, hasInterval } = this.evening();
    const hours = `${Math.floor(minutes / 60)} h ${minutes % 60} min`;
    return hasInterval ? `${hours} with an interval` : `${hours} without an interval`;
  });

  protected readonly seats$ = toObservable(this.evening).pipe(
    switchMap(({ id }) =>
      this.http.get<Seats>(`/api/evenings/${id}/seats`).pipe(catchError(() => of(null))),
    ),
  );

  protected castOf(playId: string): Observable<string> {
    return this.cast.forPlay(playId);
  }
}

@Component({
  selector: "app-reserve-box",
  template: `
    <section aria-label="Your reservation">
      <h2>{{ evening().title }}</h2>
      <label>
        Seats
        <input
          type="number"
          min="1"
          [max]="most"
          [value]="count()"
          (input)="setCount($any($event.target).valueAsNumber)"
        />
      </label>
      <button type="button" [disabled]="state() === 'sending'" (click)="reserve()">
        Reserve {{ count() }} {{ count() === 1 ? "seat" : "seats" }}
      </button>
      <button type="button" (click)="closed.emit()">Not now</button>
      @switch (state()) {
        @case ("done") {
          <p role="status">Your seats wait at the box office until half an hour before.</p>
        }
        @case ("failed") {
          <p role="alert">The seats were not reserved. Please try again.</p>
        }
      }
    </section>
  `,
})
export class ReserveBox {
  private readonly http = inject(HttpClient);

  readonly evening = input.required<Evening>();
  readonly closed = output<void>();

  protected readonly most = MOST_SEATS;
  protected readonly count = signal(2);
  /** Choosing another evening starts over. */
  protected readonly state = linkedSignal<Evening, "open" | "sending" | "done" | "failed">({
    source: this.evening,
    computation: () => "open",
  });

  protected setCount(count: number) {
    this.count.set(Math.min(Math.max(Math.trunc(count) || 1, 1), MOST_SEATS));
  }

  protected reserve() {
    if (this.state() === "sending") {
      return;
    }
    this.state.set("sending");
    const body: Reservation = { eveningId: this.evening().id, seats: this.count() };
    this.http.post("/api/reservations", body).subscribe({
      next: () => this.state.set("done"),
      error: () => this.state.set("failed"),
    });
  }
}

@Component({
  selector: "app-season-page",
  imports: [EveningCard, ReserveBox],
  template: `
    <h1>This season</h1>
    <label>
      Stage
      <select (change)="stage.set($any($event.target).value)">
        <option value="">All stages</option>
        @for (name of stages; track name) {
          <option>{{ name }}</option>
        }
      </select>
    </label>
    @if (chosen(); as evening) {
      <app-reserve-box [evening]="evening" (closed)="chosen.set(undefined)" />
    }
    @if (season.error()) {
      <p role="alert">The season could not be loaded. Please reload the page.</p>
    } @else {
      @for (evening of shown(); track evening.id) {
        <app-evening-card [evening]="evening" (chosen)="chosen.set($event)" />
      } @empty {
        <p>{{ season.isLoading() ? "One moment" : "Nothing on this stage." }}</p>
      }
    }
  `,
})
export class SeasonPage {
  protected readonly stages: Stage[] = ["main house", "studio", "courtyard"];
  protected readonly stage = signal<Stage | "">("");
  protected readonly chosen = signal<Evening | undefined>(undefined);
  protected readonly season = httpResource<Evening[]>(() => "/api/evenings", { defaultValue: [] });

  protected readonly shown = computed(() => {
    const stage = this.stage();
    const evenings = this.season.hasValue() ? this.season.value() : [];
    return stage ? evenings.filter((evening) => evening.stage === stage) : evenings;
  });
}
