import { AsyncPipe } from "@angular/common";
import { HttpClient } from "@angular/common/http";
import { Component, inject } from "@angular/core";

type Plan = { id: string; name: string; seats: number };

@Component({
  selector: "app-plans",
  imports: [AsyncPipe],
  template: `
    @for (plan of plans$ | async; track plan.id) {
      <p>{{ plan.name }}: {{ plan.seats }} seats</p>
    }
  `,
})
export class Plans {
  private readonly http = inject(HttpClient);
  protected readonly plans$ = this.http.get<Plan[]>("/api/plans");
}
