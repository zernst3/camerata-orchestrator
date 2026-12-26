import { DecimalPipe, PercentPipe } from "@angular/common";
import { httpResource } from "@angular/common/http";
import {
  afterRenderEffect,
  Component,
  computed,
  DestroyRef,
  type ElementRef,
  inject,
  input,
  signal,
  viewChild,
} from "@angular/core";
import { Chart, type ChartConfiguration, registerables } from "chart.js";

/** The figures of the practice that the owners look at before their meeting each quarter. */

Chart.register(...registerables);

type Month = {
  month: string;
  visits: number;
  missed: number;
  newPatients: number;
  slots: number;
  cents: number;
};
type Therapist = { id: string; name: string; visits: number; slots: number };
type Complaint = { name: string; visits: number };
type Figures = { months: Month[]; therapists: Therapist[]; complaints: Complaint[] };

const COLOURS = ["#2f6f6d", "#d98e4a", "#7a5c99", "#b8433f", "#5b8c3a", "#3f6fb5", "#8a8a8a"];
const SPANS = [3, 6, 12, 24];

function sumOf(months: Month[], field: "visits" | "missed" | "newPatients" | "slots" | "cents") {
  return months.reduce((sum, month) => sum + month[field], 0);
}

function visitsByMonth(months: Month[]): ChartConfiguration {
  return {
    type: "bar",
    data: {
      labels: months.map((month) => month.month),
      datasets: [
        { label: "Came", data: months.map((m) => m.visits), backgroundColor: COLOURS[0] },
        { label: "Missed", data: months.map((m) => m.missed), backgroundColor: COLOURS[3] },
      ],
    },
    options: {
      responsive: true,
      scales: { x: { stacked: true }, y: { stacked: true, beginAtZero: true } },
      plugins: { legend: { position: "bottom" } },
    },
  };
}

function incomeByMonth(months: Month[]): ChartConfiguration {
  return {
    type: "line",
    data: {
      labels: months.map((month) => month.month),
      datasets: [
        {
          label: "Income in euros",
          data: months.map((month) => month.cents / 100),
          borderColor: COLOURS[1],
          tension: 0.25,
        },
        {
          label: "New patients",
          data: months.map((month) => month.newPatients),
          borderColor: COLOURS[2],
          yAxisID: "people",
        },
      ],
    },
    options: {
      responsive: true,
      interaction: { mode: "index", intersect: false },
      scales: {
        y: { beginAtZero: true },
        people: { position: "right", beginAtZero: true, grid: { drawOnChartArea: false } },
      },
      plugins: { legend: { position: "bottom" } },
    },
  };
}

function complaintsAsRing(complaints: Complaint[]): ChartConfiguration {
  return {
    type: "doughnut",
    data: {
      labels: complaints.map((complaint) => complaint.name),
      datasets: [{ data: complaints.map((c) => c.visits), backgroundColor: COLOURS }],
    },
    options: { responsive: true, plugins: { legend: { position: "right" } } },
  };
}

@Component({
  selector: "app-figure-chart",
  template: `
    <figure>
      <figcaption>{{ caption() }}</figcaption>
      <canvas #canvas role="img" [attr.aria-label]="caption()"></canvas>
    </figure>
  `,
})
export class FigureChart {
  readonly caption = input.required<string>();
  readonly config = input.required<ChartConfiguration>();

  private readonly canvas = viewChild.required<ElementRef<HTMLCanvasElement>>("canvas");
  private chart?: Chart;

  constructor() {
    afterRenderEffect(() => {
      const config = this.config();
      this.chart?.destroy();
      this.chart = new Chart(this.canvas().nativeElement, config);
    });
    inject(DestroyRef).onDestroy(() => this.chart?.destroy());
  }
}

@Component({
  selector: "app-statistics-page",
  imports: [DecimalPipe, FigureChart, PercentPipe],
  template: `
    <h1>Statistics</h1>
    <div role="group" aria-label="Months to show">
      @for (months of spans; track months) {
        <button type="button" [attr.aria-pressed]="months === span()" (click)="span.set(months)">
          {{ months }} months
        </button>
      }
    </div>
    @if (figures.error()) {
      <p role="alert">The figures could not be loaded. Please reload the page.</p>
    } @else if (figures.hasValue()) {
      <dl>
        <dt>Visits</dt>
        <dd>{{ totals().visits | number }}</dd>
        <dt>Missed</dt>
        <dd>{{ totals().missedShare | percent: "1.0-1" }}</dd>
        <dt>Slots in use</dt>
        <dd>{{ totals().useShare | percent: "1.0-1" }}</dd>
        <dt>New patients</dt>
        <dd>{{ totals().newPatients | number }}</dd>
      </dl>
      <app-figure-chart caption="Visits by month" [config]="visits()" />
      <app-figure-chart caption="Income and new patients" [config]="income()" />
      <app-figure-chart caption="What people come for" [config]="complaints()" />
      <table>
        <caption>
          Therapists by use of their slots
        </caption>
        <thead>
          <tr>
            <th scope="col">Name</th>
            <th scope="col">Visits</th>
            <th scope="col">Slots in use</th>
          </tr>
        </thead>
        <tbody>
          @for (person of therapists(); track person.id) {
            <tr>
              <td>{{ person.name }}</td>
              <td>{{ person.visits | number }}</td>
              <td>{{ person.share | percent }}</td>
            </tr>
          }
        </tbody>
      </table>
    } @else {
      <p role="status">Adding up</p>
    }
  `,
})
export class StatisticsPage {
  protected readonly spans = SPANS;
  protected readonly span = signal(12);
  protected readonly figures = httpResource<Figures>(() => ({
    url: "/api/figures",
    params: { months: this.span() },
  }));

  private readonly known = computed<Figures>(() =>
    this.figures.hasValue() ? this.figures.value() : { months: [], therapists: [], complaints: [] },
  );

  protected readonly totals = computed(() => {
    const { months } = this.known();
    const visits = sumOf(months, "visits");
    const missed = sumOf(months, "missed");
    return {
      visits,
      newPatients: sumOf(months, "newPatients"),
      missedShare: missed / Math.max(visits + missed, 1),
      useShare: visits / Math.max(sumOf(months, "slots"), 1),
    };
  });

  protected readonly visits = computed(() => visitsByMonth(this.known().months));
  protected readonly income = computed(() => incomeByMonth(this.known().months));
  protected readonly complaints = computed(() => complaintsAsRing(this.known().complaints));

  protected readonly therapists = computed(() =>
    this.known()
      .therapists.map((person) => ({ ...person, share: person.visits / Math.max(person.slots, 1) }))
      .sort((a, b) => b.share - a.share),
  );
}
