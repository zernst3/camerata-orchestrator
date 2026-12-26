import { HttpClient, httpResource } from "@angular/common/http";
import { Component, computed, inject, signal } from "@angular/core";
import { firstValueFrom } from "rxjs";

type Slot = { id: string; day: string; time: string; room: string; patient: string | null };

const MOVE = { back: -7, on: 7 };

function plusDays(day: string, days: number): string {
  const moved = new Date(`${day}T00:00:00Z`);
  moved.setUTCDate(moved.getUTCDate() + days);
  return moved.toISOString().slice(0, 10);
}

function thisMonday(): string {
  const now = new Date();
  const today = new Date(Date.UTC(now.getFullYear(), now.getMonth(), now.getDate()));
  return plusDays(today.toISOString().slice(0, 10), -((today.getUTCDay() + 6) % 7));
}

/** One week of the practice, with a button to free a slot when a patient calls it off. */
@Component({
  selector: "app-calendar-page",
  template: `
    <h1>Week from {{ monday() }}</h1>
    <button type="button" (click)="turn('back')">Week before</button>
    <button type="button" (click)="turn('on')">Next week</button>
    @if (message()) {
      <p role="alert">{{ message() }}</p>
    }
    @if (slots.error()) {
      <p role="alert">The week could not be loaded. Please reload the page.</p>
    }
    <div class="week">
      @for (day of days(); track day.date) {
        <section>
          <h2>{{ day.date }}</h2>
          <ul>
            @for (slot of day.slots; track slot.id) {
              <li>
                {{ slot.time }}, room {{ slot.room }}
                @if (slot.patient) {
                  <strong>{{ slot.patient }}</strong>
                  <button type="button" [disabled]="freeing()" (click)="free(slot)">Free it</button>
                } @else {
                  <span>free</span>
                }
              </li>
            } @empty {
              <li>{{ slots.hasValue() ? "Closed" : "Not known yet" }}</li>
            }
          </ul>
        </section>
      }
    </div>
  `,
})
export class CalendarPage {
  private readonly http = inject(HttpClient);

  protected readonly monday = signal(thisMonday());
  protected readonly freeing = signal(false);
  protected readonly message = signal("");
  protected readonly slots = httpResource<Slot[]>(() => ({
    url: "/api/slots",
    params: { from: this.monday() },
  }));

  protected readonly days = computed(() => {
    const slots = this.slots.hasValue() ? this.slots.value() : [];
    return Array.from({ length: 6 }, (_, n) => plusDays(this.monday(), n)).map((date) => ({
      date,
      slots: slots.filter((slot) => slot.day === date),
    }));
  });

  protected turn(way: keyof typeof MOVE) {
    this.monday.update((monday) => plusDays(monday, MOVE[way]));
  }

  protected async free(slot: Slot) {
    this.freeing.set(true);
    this.message.set("");
    try {
      await firstValueFrom(this.http.delete(`/api/slots/${slot.id}/patient`));
      this.slots.reload();
    } catch {
      this.message.set(`The slot at ${slot.time} is still taken. Please try again.`);
    } finally {
      this.freeing.set(false);
    }
  }
}
