import { HttpClient } from "@angular/common/http";
import { Component, computed, inject, Injectable, output, signal } from "@angular/core";
import { takeUntilDestroyed, toSignal } from "@angular/core/rxjs-interop";
import { FormControl, ReactiveFormsModule } from "@angular/forms";
import {
  catchError,
  debounceTime,
  distinctUntilChanged,
  map,
  mergeMap,
  type Observable,
  of,
  startWith,
  Subject,
  switchMap,
  timeout,
} from "rxjs";

type Patient = { id: string; name: string; bornOn: string };
type Visit = { id: string; time: string; patient: string; therapist: string; arrived: boolean; unsaved?: boolean };
type MonthCount = { visits: number; missed: number };
type Loaded<T> = { state: "idle" } | { state: "loading" } | { state: "failed" } | { state: "ready"; data: T };

const MONTHS = "January February March April May June July August September October November December".split(" ");

function loaded<T>(request: Observable<T>): Observable<Loaded<T>> {
  return request.pipe(
    timeout(10_000),
    map((data): Loaded<T> => ({ state: "ready", data })),
    startWith<Loaded<T>>({ state: "loading" }),
    catchError(() => of<Loaded<T>>({ state: "failed" })),
  );
}

@Injectable({ providedIn: "root" })
export class DeskApi {
  private readonly http = inject(HttpClient);

  patients(words: string) {
    return this.http.get<Patient[]>("/api/patients", { params: { words, limit: 10 } });
  }

  month(month: number) {
    return this.http.get<MonthCount>("/api/visits/count", { params: { month: month + 1 } });
  }

  today() {
    return this.http.get<Visit[]>("/api/visits/today");
  }

  arrived(visitId: string) {
    return this.http.put<void>(`/api/visits/${visitId}/arrival`, {});
  }

  call(patientId: string) {
    return this.http.post<void>("/api/call-backs", { patientId });
  }
}

/** Finds a patient by name while the desk types, and hands on the one that is picked. */
@Component({
  selector: "patient-picker",
  imports: [ReactiveFormsModule],
  template: `
    <label>Patient <input type="search" autocomplete="off" [formControl]="words" /></label>
    @let answer = found();
    @if (answer.state === "loading") {
      <p>Searching…</p>
    } @else if (answer.state === "failed") {
      <p role="alert">The search did not work. Please type the name again.</p>
    } @else if (answer.state === "ready") {
      <ul>
        @for (patient of answer.data; track patient.id) {
          <li>
            <button type="button" (click)="picked.emit(patient)">{{ patient.name }}, {{ patient.bornOn }}</button>
          </li>
        } @empty {
          <li>Nobody of this name.</li>
        }
      </ul>
    }
  `,
})
export class PatientPicker {
  private readonly api = inject(DeskApi);
  readonly picked = output<Patient>();
  readonly words = new FormControl("", { nonNullable: true });

  readonly found = toSignal(
    this.words.valueChanges.pipe(
      map((words) => words.trim()),
      debounceTime(200),
      distinctUntilChanged(),
      switchMap((words) =>
        words.length < 2 ? of<Loaded<Patient[]>>({ state: "idle" }) : loaded(this.api.patients(words)),
      ),
    ),
    { initialValue: { state: "idle" } as Loaded<Patient[]> },
  );
}

/** The visits of today. The list of the day is small, so the desk filters it in the browser. */
@Component({
  selector: "today-list",
  imports: [ReactiveFormsModule],
  template: `
    <h2>Today</h2>
    <label>Therapist or patient <input type="search" [formControl]="filter" /></label>
    @if (problem()) {
      <p role="alert">{{ problem() }}</p>
    }
    <ul>
      @for (visit of shown(); track visit.id) {
        <li>
          {{ visit.time }} {{ visit.patient }} with {{ visit.therapist }}
          @if (visit.arrived) {
            <span>is here</span>
          } @else {
            <button type="button" (click)="arrivals.next(visit.id)">{{ visit.patient }} is here</button>
            @if (visit.unsaved) {
              <span role="alert">This was not saved. Please press the button again.</span>
            }
          }
        </li>
      }
    </ul>
  `,
})
export class TodayList {
  private readonly api = inject(DeskApi);
  readonly filter = new FormControl("", { nonNullable: true });
  readonly arrivals = new Subject<string>();
  readonly problem = signal("");
  private readonly visits = signal<Visit[]>([]);
  private readonly wanted = toSignal(this.filter.valueChanges, { initialValue: "" });

  readonly shown = computed(() => {
    const wanted = this.wanted().trim().toLowerCase();
    return this.visits().filter((v) => `${v.therapist} ${v.patient}`.toLowerCase().includes(wanted));
  });

  constructor() {
    this.api
      .today()
      .pipe(timeout(10_000), takeUntilDestroyed())
      .subscribe({
        next: (visits) => this.visits.set(visits),
        error: () => this.problem.set("The visits of today could not be loaded. Please load the page again."),
      });

    this.arrivals
      .pipe(
        mergeMap((id) =>
          this.api.arrived(id).pipe(
            timeout(10_000),
            map(() => ({ id, saved: true })),
            catchError(() => of({ id, saved: false })),
          ),
        ),
        takeUntilDestroyed(),
      )
      .subscribe(({ id, saved }) =>
        this.visits.update((all) =>
          all.map((v) => (v.id === id ? { ...v, arrived: v.arrived || saved, unsaved: !saved } : v)),
        ),
      );
  }
}

/** How many visits a month had, for the talk with the health insurers. */
@Component({
  selector: "month-count",
  imports: [ReactiveFormsModule],
  template: `
    <h2>Visits this year</h2>
    <select aria-label="Month" [formControl]="month">
      @for (name of months; track name) {
        <option [ngValue]="$index">{{ name }}</option>
      }
    </select>
    @let answer = count();
    @if (answer.state === "ready") {
      <p>{{ answer.data.visits }} visits, {{ answer.data.missed }} missed</p>
    } @else if (answer.state === "failed") {
      <p role="alert">The numbers could not be loaded.</p>
    } @else {
      <p>Counting…</p>
    }
  `,
})
export class MonthCounter {
  private readonly api = inject(DeskApi);
  readonly months = MONTHS;
  readonly month = new FormControl(new Date().getMonth(), { nonNullable: true });

  readonly count = toSignal(
    this.month.valueChanges.pipe(
      startWith(this.month.value),
      switchMap((month) => loaded(this.api.month(month))),
    ),
    { initialValue: { state: "loading" } as Loaded<MonthCount> },
  );
}

@Component({
  selector: "front-desk",
  imports: [MonthCounter, PatientPicker, TodayList],
  template: `
    <h1>Front desk</h1>
    <h2>Call back</h2>
    <fieldset [disabled]="status() === 'saving'">
      <patient-picker (picked)="patient.set($event); status.set('open')" />
    </fieldset>
    @if (patient(); as chosen) {
      <p>
        {{ chosen.name }}, born on {{ chosen.bornOn }}
        <button type="button" [disabled]="status() === 'saving'" (click)="callBack(chosen)">Ask to call back</button>
      </p>
    }
    @if (status() === "saved") {
      <p role="status">A therapist will call today.</p>
    } @else if (status() === "failed") {
      <p role="alert">This was not saved. Please try again.</p>
    }
    <today-list />
    <month-count />
  `,
})
export class FrontDesk {
  private readonly api = inject(DeskApi);
  readonly patient = signal<Patient | null>(null);
  readonly status = signal<"open" | "saving" | "saved" | "failed">("open");

  callBack(patient: Patient) {
    this.status.set("saving");
    this.api
      .call(patient.id)
      .pipe(timeout(10_000))
      .subscribe({ next: () => this.status.set("saved"), error: () => this.status.set("failed") });
  }
}
