import { Component, input } from "@angular/core";

@Component({
  selector: "app-total",
  template: `<p>{{ total() }}</p>`,
})
export class Total {
  readonly total = input.required<number>();
}
