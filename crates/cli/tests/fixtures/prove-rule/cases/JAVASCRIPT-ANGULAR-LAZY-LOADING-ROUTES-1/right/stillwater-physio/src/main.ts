import { HttpClient, httpResource, provideHttpClient } from "@angular/common/http";
import { Component, inject } from "@angular/core";
import { bootstrapApplication } from "@angular/platform-browser";
import {
  type CanActivateFn,
  provideRouter,
  RouterLink,
  RouterLinkActive,
  RouterOutlet,
  type Routes,
} from "@angular/router";
import { catchError, map, of } from "rxjs";

type Visit = { id: string; startsAt: string; patient: string; room: string };

const CLOCK = new Intl.DateTimeFormat("en-IE", { timeStyle: "short", timeZone: "Europe/Dublin" });

/** The first page after signing in: who comes today. */
@Component({
  selector: "app-today-page",
  template: `
    <h1>Today</h1>
    @if (visits.error()) {
      <p role="alert">Today's visits could not be loaded. Please reload the page.</p>
    } @else if (visits.hasValue()) {
      <ul>
        @for (visit of visits.value(); track visit.id) {
          <li>
            {{ timeOf(visit) }} {{ visit.patient }}, room {{ visit.room }}
          </li>
        } @empty {
          <li>Nobody is booked today.</li>
        }
      </ul>
    }
  `,
})
class TodayPage {
  protected readonly visits = httpResource<Visit[]>(() => "/api/visits/today");

  protected timeOf(visit: Visit): string {
    return CLOCK.format(new Date(visit.startsAt));
  }
}

@Component({
  selector: "app-root",
  imports: [RouterLink, RouterLinkActive, RouterOutlet],
  template: `
    <nav aria-label="Pages">
      <a routerLink="/" routerLinkActive="here" [routerLinkActiveOptions]="{ exact: true }">Today</a>
      <a routerLink="/calendar" routerLinkActive="here">Calendar</a>
      <a routerLink="/billing" routerLinkActive="here">Billing</a>
      <a routerLink="/statistics" routerLinkActive="here">Statistics</a>
    </nav>
    <main><router-outlet /></main>
  `,
})
class App {}

/** The sign-in page belongs to the server. Each request is checked there again. */
const signedIn: CanActivateFn = () =>
  inject(HttpClient)
    .get("/api/me")
    .pipe(
      map(() => true),
      catchError(() => {
        location.assign("/sign-in");
        return of(false);
      }),
    );

const routes: Routes = [
  { path: "", pathMatch: "full", component: TodayPage, canActivate: [signedIn], title: "Today" },
  {
    path: "calendar",
    canActivate: [signedIn],
    title: "Calendar",
    loadComponent: () => import("./calendar/calendar-page").then((m) => m.CalendarPage),
  },
  {
    path: "billing",
    canActivate: [signedIn],
    title: "Billing",
    loadComponent: () => import("./billing/billing-page").then((m) => m.BillingPage),
  },
  {
    path: "statistics",
    canActivate: [signedIn],
    title: "Statistics",
    loadComponent: () => import("./statistics/statistics-page").then((m) => m.StatisticsPage),
  },
  { path: "**", redirectTo: "" },
];

bootstrapApplication(App, {
  providers: [provideHttpClient(), provideRouter(routes)],
}).catch((error: unknown) => console.error("the app did not start", error));
