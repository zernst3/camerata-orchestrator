import { ChangeDetectionStrategy, Component, input } from "@angular/core";

@Component({
  selector: "app-total",
  changeDetection: ChangeDetectionStrategy.Eager,
  template: `<p>{{ total() }}</p>`,
})
export class Total {
  readonly total = input.required<number>();
}
