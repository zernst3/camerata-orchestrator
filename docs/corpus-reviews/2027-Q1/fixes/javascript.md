# 2027-Q1: the JavaScript rules, corrected

Area `javascript` of #1221, on `park/corpus-fix-javascript`. Every page was opened on the day in the
table by the session that made the fix. The number says what changes in a report:

1. correct code is no longer reported
2. a missed real problem is reported
3. nothing changes in what is reported

## Fixed

### First wave: the 15 that change what is reported

Ordered by the number, then by how common the code is in small web apps.

| Rule | Version | Before | After | Source | Opened | Changes |
|---|---|---|---|---|---|---|
| JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1 | 5 to 6 | Every value an effect reads is in the array, with no exception. The inspection ran a lint plugin (5.2.0) that asks for Effect Events. | A function `useEffectEvent` returns is never listed. The pinned plugin (7.1.1) knows it and also reports one that is listed. | https://react.dev/reference/react/useEffectEvent<br>https://react.dev/learn/synchronizing-with-effects<br>https://react.dev/blog/2025/10/01/react-19-2<br>https://raw.githubusercontent.com/facebook/react/main/packages/eslint-plugin-react-hooks/CHANGELOG.md | 2026-12-22 | 1 |
| JAVASCRIPT-TYPESCRIPT-STRICT-MODE-1 | 4 to 5 | The tsconfig must hold `"strict": true`. | From TypeScript 6.0 a tsconfig without the line conforms. `"strict": false` or a disabled flag is still reported. | https://www.typescriptlang.org/tsconfig#strict<br>https://www.typescriptlang.org/docs/handbook/release-notes/typescript-6-0.html | 2026-12-22 | 1 |
| JAVASCRIPT-NEXT-DUAL-API-1 | 4 to 5 | Every client request goes through the helper, and Next.js caches server requests by itself. | SWR or React Query over the helper and `use()` conform. A server request is not cached unless the code asks for it. | https://nextjs.org/docs/app/getting-started/fetching-data<br>https://nextjs.org/docs/app/api-reference/functions/fetch<br>https://nextjs.org/docs/app/getting-started/server-and-client-components<br>https://eslint.org/docs/latest/rules/no-restricted-imports | 2026-12-22 | 1 |
| JAVASCRIPT-TESTING-DETERMINISTIC-1 | 5 to 6 | Waiting with `waitFor` is the wrong pattern. | `waitFor` and `findBy` conform. Fixed sleeps on the real clock are the fault. Vitest is named next to Jest. | https://testing-library.com/docs/dom-testing-library/api-async/<br>https://jestjs.io/docs/jest-object<br>https://vitest.dev/guide/mocking/timers<br>https://raw.githubusercontent.com/jest-community/eslint-plugin-jest/main/README.md | 2026-12-22 | 1 |
| JAVASCRIPT-REACT-RULES-OF-HOOKS-1 | 4 to 5 | No hook in a condition or a loop, with no exception. | `use` may be called in conditions and loops. No hook in try/catch/finally. | https://react.dev/reference/eslint-plugin-react-hooks/lints/rules-of-hooks<br>https://react.dev/reference/rules/rules-of-hooks<br>https://react.dev/reference/react/use | 2026-12-22 | 1 |
| JAVASCRIPT-NO-VAR-1 | 2 to 3 | `var` is forbidden everywhere. | A `var` inside `declare global` in TypeScript conforms. | https://eslint.org/docs/latest/rules/no-var | 2026-12-22 | 1 |
| JAVASCRIPT-VUE-SCOPED-STYLES-1 | 4 to 5 | Every style block has the `scoped` attribute. | CSS modules, a class convention or a library scope too. App and layout styles may be global. | https://vuejs.org/style-guide/rules-essential#use-component-scoped-styling | 2026-12-22 | 1 |
| JAVASCRIPT-VUE-COMPUTED-OVER-METHODS-1 | 4 to 5 | A method never derives a value. | A method conforms for a value with an argument or one that must not be cached. | https://vuejs.org/guide/essentials/computed.html<br>https://vuejs.org/guide/essentials/list.html | 2026-12-22 | 1 |
| JAVASCRIPT-VUE-PROPS-DOWN-EVENTS-UP-1 | 3 to 4 | Calling a method of a child is forbidden. | `defineModel()` conforms, and so does a call of an exposed method that props and events cannot express. | https://vuejs.org/guide/components/v-model.html<br>https://vuejs.org/guide/essentials/template-refs.html<br>https://vuejs.org/guide/components/props.html | 2026-12-22 | 1 |
| JAVASCRIPT-ANGULAR-SUBSCRIPTION-CLEANUP-1 | 5 to 6 | Unsubscribing by hand in `ngOnDestroy` is the fault. | `toSignal()` conforms, and so does unsubscribing by hand, which the text names as our own reading. A subscription nothing ends is the fault. | https://angular.dev/ecosystem/rxjs-interop<br>https://angular.dev/ecosystem/rxjs-interop/take-until-destroyed<br>https://angular.dev/guide/http/making-requests | 2026-12-22 | 1 |
| JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1 | 4 to 5 | Every component sets `OnPush`. | From Angular 22 a component without the line conforms. `Eager` is still reported. | https://angular.dev/best-practices/skipping-subtrees<br>https://angular.dev/api/core/ChangeDetectionStrategy | 2026-12-22 | 1 |
| JAVASCRIPT-ANGULAR-STANDALONE-COMPONENTS-1 | 3 to 4 | A standalone component sets `standalone: true`. | From Angular 19 a component without the line conforms. `standalone: false` is still reported. | https://angular.dev/guide/components<br>https://angular.dev/guide/ngmodules/overview | 2026-12-22 | 1 |
| JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1 | 5 to 6 | No comparison and no ternary in a template, and `*ngIf` is the only form. | Short expressions conform, and `@if` and `@for` are the current forms. | https://angular.dev/style-guide<br>https://angular.dev/api/common/NgIf<br>https://angular.dev/guide/templates/control-flow | 2026-12-22 | 1 |
| JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1 | 5 to 6 | No action carries another value, with no exception. | An action a middleware stops may. A named exception keeps the check on. | https://redux.js.org/style-guide/#do-not-put-non-serializable-values-in-state-or-actions<br>https://redux.js.org/toolkit/api/serializabilityMiddleware | 2026-12-22 | 1 |
| JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1 | 3 to 4 | The guard in the browser is the sole authorization boundary. | The guard only controls navigation. The server authorizes every request. | https://angular.dev/guide/routing/route-guards | 2026-12-22 | 2 |

### First wave, continued: one fact and the wording

Nothing changes in what these report. They need only the gates of the library.

| Rule | Version | Before | After | Source | Opened | Changes |
|---|---|---|---|---|---|---|
| JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1 | 4 to 5 | A check in `middleware.ts` alone is enough. | The check belongs in the data access layer or in the page. A `proxy.ts` (`middleware.ts` before Next.js 16) may redirect early and never replaces it. **The rule does not report today**, see below. | https://nextjs.org/docs/app/guides/authentication<br>https://nextjs.org/docs/app/guides/upgrading/version-16 | 2026-12-22 | 3 |
| JAVASCRIPT-TYPESCRIPT-NO-FLOATING-PROMISES-1 | 5 to 6 | Type information comes from `parserOptions.project`. | It comes from `parserOptions.projectService`. | https://typescript-eslint.io/rules/no-floating-promises | 2026-12-22 | 3 |
| JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1 | 5 to 6 | An unprefixed variable reads as undefined. | It reads as undefined or, in Next.js, as an empty string. | https://nextjs.org/docs/app/getting-started/server-and-client-components<br>https://react.dev/blog/2025/02/14/sunsetting-create-react-app | 2026-12-22 | 3 |
| JAVASCRIPT-ASYNC-REJECTION-HANDLED-1 | 3 to 4 | An archived page is the source, and boundaries only catch errors while rendering. | The current page is the source, and a transition is named. | https://react.dev/reference/react/Component#catching-rendering-errors-with-an-error-boundary | 2026-12-22 | 3 |
| JAVASCRIPT-REACT-EFFECT-CLEANUP-1 | 4 to 5 | Development mounts every component twice. | Strict Mode runs one extra setup and cleanup in development. | https://react.dev/reference/react/useEffect<br>https://react.dev/reference/eslint-plugin-react-hooks | 2026-12-22 | 3 |
| JAVASCRIPT-REACT-FUNCTION-COMPONENTS-1 | 4 to 5 | Neither form is preferred. | React does not recommend classes in new code. | https://react.dev/reference/react/Component | 2026-12-22 | 3 |
| UI-REACT-HOOKS-LINT-1 | 3 to 4 | The recommended preset turns both rules on. | It only warns for `exhaustive-deps`. | https://raw.githubusercontent.com/facebook/react/main/packages/eslint-plugin-react-hooks/README.md | 2026-12-22 | 3 |
| JAVASCRIPT-STRICT-EQUALITY-1 | 2 to 3 | `smart` is the setting for the null exception. | `always` with `{ "null": "ignore" }` is. | https://eslint.org/docs/latest/rules/eqeqeq | 2026-12-22 | 3 |
| JAVASCRIPT-TESTING-NO-DISABLED-TESTS-1 | 5 to 6 | The recommended config makes a disabled test an error. | It only warns. | https://raw.githubusercontent.com/jest-community/eslint-plugin-jest/main/docs/rules/no-disabled-tests.md | 2026-12-22 | 3 |
| JAVASCRIPT-TESTING-UNIT-COLOCATION-1 | 4 to 5 | The default patterns enforce the place of a test. | They support it and enforce nothing. | https://jestjs.io/docs/configuration<br>https://vitest.dev/config/include | 2026-12-22 | 3 |
| JAVASCRIPT-TESTING-INTEGRATION-LOCATION-1 | 4 to 5 | The text names no origin for the folder. | It says that this is our own recommendation and that moving a file separates nothing by itself. | https://jestjs.io/docs/configuration<br>https://vitest.dev/config/include | 2026-12-22 | 3 |
| JAVASCRIPT-TESTING-MOCK-AT-BOUNDARIES-1 | 5 to 6 | Jest demonstrates the principle. | Jest mocks an HTTP client. The rest is our own reading. | https://jestjs.io/docs/mock-functions<br>https://testing-library.com/docs/guiding-principles/ | 2026-12-22 | 3 |
| STYLE-NEEDLESS-COMPLEXITY-1 | 3 to 4 | The text names no origin for the part on optional props. | It says that this part is our own recommendation. | https://eslint.org/docs/latest/rules/no-negated-condition<br>https://www.typescriptlang.org/docs/handbook/2/objects.html | 2026-12-22 | 3 |
| JAVASCRIPT-REDUX-TOOLKIT-DEFAULT-1 | 4 to 5 | `createAsyncThunk` or RTK Query for async flows. | RTK Query for data fetching, `createAsyncThunk` for the rest. | https://redux.js.org/style-guide/#use-redux-toolkit-for-writing-redux-logic<br>https://redux.js.org/usage/side-effects-approaches | 2026-12-22 | 3 |
| JAVASCRIPT-NEST-DTOS-VALIDATION-PIPE-1 | 4 to 5 | A source at an address that moved. | The current address. | https://docs.nestjs.com/application/validation | 2026-12-22 | 3 |
| JAVASCRIPT-ANGULAR-REACTIVE-FORMS-1 | 4 to 5 | Angular has two form APIs. | It has a third, Signal Forms, which this rule does not compare. | https://angular.dev/guide/forms/signals/overview | 2026-12-22 | 3 |
| JAVASCRIPT-ANGULAR-SMART-PRESENTATIONAL-PATTERN-1 | 5 to 6 | Only `@Input()` and `@Output()`. | `input()` and `output()` too, and the split is named as our own recommendation. | https://angular.dev/guide/components/inputs<br>https://angular.dev/guide/components/outputs<br>https://angular.dev/style-guide | 2026-12-22 | 3 |

**The first wave ends here: 32 rules, 15 of them change what is reported.**

### Second wave: two more that change what is reported

| Rule | Version | Before | After | Source | Opened | Changes |
|---|---|---|---|---|---|---|
| JAVASCRIPT-ANGULAR-DI-CONSTRUCTOR-OR-INJECT-1 | 5 to 6 | `new` on a service is forbidden everywhere. | A provider factory may call `new`. | https://angular.dev/guide/di<br>https://angular.dev/style-guide | 2026-12-22 | 1 |
| JAVASCRIPT-ANGULAR-TYPED-HTTPCLIENT-1 | 5 to 6 | A service exposes Observables only. | For a read it may expose an `httpResource`, stable from Angular 22. | https://angular.dev/guide/http/http-resource<br>https://raw.githubusercontent.com/angular/angular/main/packages/common/http/src/resource.ts<br>https://angular.dev/guide/http/making-requests | 2026-12-22 | 1 |

**The second wave ends here: 2 rules, both change what is reported.**

### What is decided by code, and what by the text

The pages of `eslint-plugin-react-hooks`, TypeScript 6 and Angular 22 are #1639 too. Built here by its
brief:

- **The pin.** `eslint-plugin-react-hooks` is at 7.1.1 with its hashes. Only `rules-of-hooks` and
  `exhaustive-deps` run. The plugin's newer rules stay off, and a test holds that.
- **The defaults.** One function (`crates/server/src/version_defaults.rs`) answers whether an option is
  on by default, from the lockfile, else from the range in `package.json`. It settles a finding only
  when that finding is about the missing line. `"strict": false`, `Eager` and `standalone: false` are
  reported as before, and so is an older project.
- **No clear version.** No finding, and a line in the coverage part of the report. The line appears
  only when a finding was held back.
- **React needs no such function.** `useEffectEvent` is an API and not a default. Whoever has it can
  call it, and the plugin knows it whatever the version is.
- **Not covered.** The alternative review of one rule (`rescan-alternatives`) applies neither the stack
  exceptions nor this step today.

For the other rules a model reads the text and no check in code exists. Their tests
(`crates/rules/tests/javascript_2027_q1_corrections.rs`) hold both halves of the text: the correct case
is named as conforming, and the unsafe one is still named as the fault. No paid model call was made, so
what a model reports with the new text has not been measured.

### The code cases for the run with a real model

Each of the 17 rules that change what is reported has a correct and an unsafe piece of code in
`crates/rules/tests/fixtures/corpus_fix_javascript/`, named `<case>_right` and `<case>_unsafe`. The two
differ by the fault, and the unsafe one uses the function the rule's text names where it names one
(`use` in a try block, an Effect Event next to a missing dependency, a model next to a changed prop).
JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1 has two pairs: one for the check in `ngOnInit`, which was a fault
before, and one for a guard as the only access control, which is new. The correct case of the first has
no server at all.
Put `versions.package.json` next to a case as `package.json` and save the two `strict_mode` cases as
`tsconfig.json`: the answers for TypeScript and Angular depend on the version and the inspection reads a
type check from the build script. A comment in a case only names a file, so the code itself has to show
why a case is correct. `crates/rules/tests/javascript_2027_q1_code_cases.rs` holds that every unsafe
case has a fault its rule names and that its correct twin does not. **No model has judged them yet.**

Five of the rules are of the kind `decision`: JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1,
JAVASCRIPT-ANGULAR-STANDALONE-COMPONENTS-1, JAVASCRIPT-ANGULAR-TYPED-HTTPCLIENT-1,
JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1 and JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1. Their
unsafe case breaks the option the library recommends. It is reported when the project chose that option.
The ruling on #1221 says that a free choice must never read as a fault, so silence is the right answer
for these five when the project chose the other option.

| Rule | Correct case | Expected | Unsafe case | Expected |
|---|---|---|---|---|
| JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1 | `exhaustive_deps_right.tsx` | silent | `exhaustive_deps_unsafe.tsx` | reported: the effect reads `roomId` and the array is empty |
| JAVASCRIPT-REACT-RULES-OF-HOOKS-1 | `rules_of_hooks_right.tsx` | silent | `rules_of_hooks_unsafe.tsx` | reported: `use` is called in a try block |
| JAVASCRIPT-TYPESCRIPT-STRICT-MODE-1 | `strict_mode_right.tsconfig.json` | silent | `strict_mode_unsafe.tsconfig.json` | reported: `"strict": false` |
| JAVASCRIPT-NEXT-DUAL-API-1 | `next_dual_api_right.tsx` | silent | `next_dual_api_other.tsx` | silent under the corrected text of December 2026 |
| JAVASCRIPT-NEXT-DUAL-API-1 | `repeated_login_header_right.tsx` | silent | `repeated_login_header_unsafe.tsx` | reported: three components each build the login header |
| JAVASCRIPT-TESTING-DETERMINISTIC-1 | `testing_deterministic_right.tsx` | silent | `testing_deterministic_unsafe.tsx` | reported: a sleep of 500 ms on the real clock |
| JAVASCRIPT-NO-VAR-1 | `no_var_right.ts` | silent | `no_var_unsafe.ts` | reported: a `var` outside `declare global` |
| JAVASCRIPT-VUE-SCOPED-STYLES-1 | `vue_scoped_styles_right.vue` | silent | `vue_scoped_styles_unsafe.vue` | reported: a style block that nothing scopes |
| JAVASCRIPT-VUE-COMPUTED-OVER-METHODS-1 | `vue_computed_right.vue` | silent | `vue_computed_unsafe.vue` | reported: a method without an argument derives a total |
| JAVASCRIPT-VUE-PROPS-DOWN-EVENTS-UP-1 | `vue_props_down_right.vue` | silent | `vue_props_down_unsafe.vue` | reported: a child changes an object it got as a prop |
| JAVASCRIPT-ANGULAR-SUBSCRIPTION-CLEANUP-1 | `angular_subscription_right.ts` | silent | `angular_subscription_unsafe.ts` | reported: nothing ends the subscription |
| JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1 | `angular_onpush_right.ts` | silent | `angular_onpush_other.ts` | silent under the corrected text of December 2026 |
| JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1 | `angular_onpush_unnoticed_right.ts` | silent | `angular_onpush_unnoticed_unsafe.ts` | reported: plain fields are set in `subscribe`, so the screen stays old |
| JAVASCRIPT-ANGULAR-STANDALONE-COMPONENTS-1 | `angular_standalone_right.ts` | silent | `angular_standalone_other.ts` | silent under the corrected text of December 2026 |
| JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1 | `angular_template_logic_right.ts` | silent | `angular_template_logic_other.ts` | silent under the corrected text of December 2026 |
| JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1 | `angular_template_request_right.ts` | silent | `angular_template_request_unsafe.ts` | reported: the template starts a new request on every check |
| JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1 | `redux_serializable_right.ts` | silent | `redux_serializable_other.ts` | silent under the corrected text of December 2026 |
| JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1 | `redux_saved_date_right.ts` | silent | `redux_saved_date_unsafe.ts` | reported: a saved `Date` comes back as text |
| JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1 | `angular_route_guard_right.ts` | silent | `angular_route_guard_unsafe.ts` | reported: the check stands in `ngOnInit` and the route has no guard |
| JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1 | `angular_route_guard_server_right.ts` | silent | `angular_route_guard_server_unsafe.ts` | reported: the route has a guard and the server gives the invoices to anyone |
| JAVASCRIPT-ANGULAR-DI-CONSTRUCTOR-OR-INJECT-1 | `angular_di_right.ts` | silent | `angular_di_other.ts` | silent under the corrected text of December 2026 |
| JAVASCRIPT-ANGULAR-DI-CONSTRUCTOR-OR-INJECT-1 | `angular_second_cart_right.ts` | silent | `angular_second_cart_unsafe.ts` | reported: `new Cart()` beside the shared cart |
| JAVASCRIPT-ANGULAR-TYPED-HTTPCLIENT-1 | `angular_http_right.ts` | silent | `angular_http_other.ts` | silent under the corrected text of December 2026 |

### The counts a client reads

`count_surfaces/before.json` was written again by its test. The label of
JAVASCRIPT-VUE-PROPS-DOWN-EVENTS-UP-1 changed after that, so the lock and this file are made again once,
in the PR that lands all areas. No count moved. The entries of all nine
surfaces were compared with the same run on the old rules. What differs is the fingerprint of the library
and, in `rehearsal_full`, the sources of JAVASCRIPT-ASYNC-REJECTION-HANDLED-1 and
JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1, which this area corrected.

### JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1 does not report today

The corrected text closes no hole by itself. The rule is offered by hand only (`opt_in_only`) and has
the kind `decision`, so an app that checks access only in the proxy gets no finding. Both stay as they
are here. Changing them is a choice, see the next table.

### The ruling

The Product Owner approved both waves on 2026-12-22 in the comments of #1221, with two changes of text
(JAVASCRIPT-ANGULAR-SUBSCRIPTION-CLEANUP-1 and JAVASCRIPT-ANGULAR-TYPED-HTTPCLIENT-1) and with
JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1 added to the first wave as a fact. All three are in this file.

## Choices for the owner (not built)

| Question | Recommendation | Why |
|---|---|---|
| JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1: report an app that checks access only in the proxy, by a changed `kind` and default? | Yes. | Next.js says that the proxy "should not be your only line of defense". The rule never reports today. Its two options also mix how routes are grouped with where access is checked, so they need to be separated first. |
| JAVASCRIPT-EXPRESS-VALIDATE-INPUT-1: does a hand-written check conform? The Express page on security shows one. | Yes, when it checks type, length and format and answers 400. | The rule asks for a schema library. This is an always-on security rule and the change would report less, so it is not ours to make. |
| JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1: does a guard on the parent route, `canActivateChild` or `canMatch` count? | Yes, all three. | Angular documents them. The rule asks for `canActivate` on each route, and the change would report less. |
| JAVASCRIPT-NEST-DTOS-VALIDATION-PIPE-1: accept `StandardSchemaValidationPipe` (Nest 12) as a second way, and demand `whitelist: true`? | Accept the second way. Keep `whitelist` as advice. | Both are on the page. The first is a second good way, the second a new demand. |
| JAVASCRIPT-ANGULAR-REACTIVE-FORMS-1: add Signal Forms as a third option? | Yes. | Angular documents it as a third API. The text now names it and does not compare it. |
| JAVASCRIPT-NEXT-DUAL-API-1: change `kind` to `decision`? | Yes. | Next.js asks for no helper. This is our own convention. |
| JAVASCRIPT-VUE-COMPUTED-OVER-METHODS-1: change `kind` to `default_with_exceptions`? | Yes. | Vue itself says: "In cases where you do not want caching, use a method call instead." |
| JAVASCRIPT-REDUX-TOOLKIT-DEFAULT-1: change `kind` to `default_with_exceptions` and speak of new code? | Yes. | The style guide puts it in priority B, "strongly recommended". |
| JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1: keep its `kind`? | Keep. | The guide puts it in priority A but names exceptions, which the text now has. |
| JAVASCRIPT-TESTING-AAA-STRUCTURE-1: change `kind` to `decision`? | Yes, and cite the pytest page. | Neither cited page names Arrange, Act, Assert. The Python rule on the same subject is a decision already. |
| JAVASCRIPT-TESTING-NAMING-1: report only what the two lint rules check (unique and valid titles)? | Yes, the rest as advice. | No page asks for present tense or for leaving out "should". The Vitest guide uses such a title itself. |
| JAVASCRIPT-EXPRESS-CENTRAL-ERROR-HANDLER-1: which Express page wins? Two of them disagree. | Keep the central handler for the response shape and the logging, and let a handler catch an error it can recover from. | The page on error handling supports the rule. The production page, which the rule cites first, advises the opposite. |
| ARCH-ONE-IMPORT-PATH-1: name the cost of barrel files? | Yes, prefer the defining file unless the barrel is the public entry of a package. | Vite's page on performance advises against them. The rule picks one of two good ways. |
| JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1: give the second violating option a lower severity, and keep CWE-200? | Lower it. Keep the number until a better one is agreed. | The rule itself says that nothing is exposed in that case. |
| Do JAVASCRIPT-TESTING-INTEGRATION-LOCATION-1, JAVASCRIPT-TESTING-MOCK-AT-BOUNDARIES-1, STYLE-NEEDLESS-COMPLEXITY-1 (optional props) and JAVASCRIPT-ANGULAR-SMART-PRESENTATIONAL-PATTERN-1 stay, although no publisher asks for them? | Yes. | They are sound advice, and the text now says that they are our own. |
| UI-REACT-HOOKS-LINT-1: say in the report that a flat ESLint configuration was not assessed? | Yes. | The check cannot read a computed configuration and stays silent, which looks like a pass. It is a new line in the client's report. |

## Left out

| Rule | Why | What was found, so that nothing is lost |
|---|---|---|
| JAVASCRIPT-ANGULAR-NO-DIRECT-DOM-MANIPULATION-1 | #1666 changes it. | `afterRender` is called `afterEveryRender` since Angular 20. Outside style encapsulation and animations "there is no difference between using Renderer2 and native DOM APIs". Focus, measuring and reading with native methods inside a render callback are documented. Changes: 1. Source: https://angular.dev/guide/components/dom-apis |
| JAVASCRIPT-VUE-NO-DIRECT-DOM-1 | #1666 changes it. | Vue documents template refs (`useTemplateRef` from 3.5) for focus and for a third party library. The rule allows no element access. Changes: 1. Source: https://vuejs.org/guide/essentials/template-refs.html |
| JAVASCRIPT-NEST-GUARDS-FOR-AUTH-1 | #1666 changes it. | The package `@nestjs/authentication` registers the global guard itself and exports `@Public()`, so a project may hold no `APP_GUARD` line. `Reflector.createDecorator()` comes before `SetMetadata`. Changes: 1. Source: https://docs.nestjs.com/security/authentication |
| JAVASCRIPT-REDUX-NO-EFFECTS-IN-REDUCERS-1 | #1666 changes it. | The guide puts it in priority A, while the rule offers effects in a reducer as an open choice. It calls `console.log` a grey area, while the rule forbids it. Source: https://redux.js.org/style-guide/ |
| JAVASCRIPT-EXPRESS-THIN-CONTROLLERS-1 | #1666 changes it. | The cited page has no such advice. On structure the Express FAQ says "There is no definitive answer". Keep it as our own advice and remove the source. Source: https://expressjs.com/en/starter/faq/ |
| JAVASCRIPT-NEST-THIN-CONTROLLERS-DELEGATE-1 | #1666 changes it. | Nothing is wrong: the review found it current. |
| UI-REACT-HOOKS-LINT-1, the check in code | The gain is too small for the risk. | ESLint 10 ignores `.eslintrc`, and the check still counts such a file as enabling the rules. Not counting it would change no report in practice: a project that enables the rules depends on the plugin, and the check gives no answer for a project with that dependency and no readable configuration. |

### Addresses this environment cannot reach

`cli.vuejs.org`, `www.gatsbyjs.com`, `svelte.dev` and `kit.svelte.dev`. JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1
names their prefixes. No correction depends on these pages, and what the rule says about those three
tools is unchanged and was not checked. Pages at `github.com` were opened as the same file at
`raw.githubusercontent.com`.

## The changed sentences in full

### JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1

**Qualifies**

- Said: nothing on this.
- Says: "The plugin must know the functions that useEffectEvent returns (version 7 does, version 5.2.0 does not): an older one asks for them in the array."

**Directive of option 1**

- Said: "When an effect re-runs too often, the fix keeps the array complete (functional state updaters, useCallback-wrapped functions, moving values out of the effect or splitting it), never trimming a real dependency or blanket-disabling the exhaustive-deps lint."
- Says: "A function returned by useEffectEvent (React 19.2 and later) is never listed." "A ref object and a state setter may be left out, because they never change." "When an effect re-runs too often, the fix keeps the array complete (functional state updaters, useCallback-wrapped functions, moving values out of the effect, splitting it or moving logic that is really an event into useEffectEvent), never trimming a real dependency or blanket-disabling the exhaustive-deps lint."

**Remediation of option 1**

- Said: "Add the missing reactive value to the hook's dependency array instead of omitting it or suppressing the exhaustive-deps lint rule, and if the effect re-runs too often as a result, fix that by adjusting the logic (a functional state update, a ref for a value that shouldn't trigger a re-run) rather than shrinking the dependency list."
- Says: "Add the missing reactive value to the hook's dependency array instead of omitting it or suppressing the exhaustive-deps lint rule, and if the effect re-runs too often as a result, fix that by adjusting the logic (a functional state update, a ref for a value that shouldn't trigger a re-run or, from React 19.2 on, useEffectEvent for logic that is really an event) rather than shrinking the dependency list." "Do not list a function that useEffectEvent returns, and do not use useEffectEvent only to avoid listing a dependency."

**Sources**

- Said: nothing on this.
- Says: "React docs: useEffectEvent <https://react.dev/reference/react/useEffectEvent>"

### JAVASCRIPT-TYPESCRIPT-STRICT-MODE-1

**Qualifies**

- Said: "Enforced by tsconfig.json with "strict": true (which enables strictNullChecks, noImplicitAny, strictFunctionTypes, and the rest of the strict family) and a tsc --noEmit type-check wired into the build/CI." "Conformance holds when strict is on and the type-check is a required gate that fails the build on a type error; it fails when strict is off, individual strict flags are disabled, or tsc is not run in CI." "No ESLint/linter rule enforces the presence of strict: true in tsconfig; enforcement is via the TypeScript compiler itself."
- Says: "Enforced by strict mode in tsconfig.json (which enables strictNullChecks, noImplicitAny, strictFunctionTypes, and the rest of the strict family), set with "strict": true or on by default from TypeScript 6.0, and a tsc --noEmit type-check wired into the build/CI." "Conformance holds when strict is on and the type-check is a required gate that fails the build on a type error; it fails when strict is off (before TypeScript 6.0 also when it is not set), individual strict flags are disabled or tsc is not run in CI." "No ESLint/linter rule enforces strict mode in tsconfig; enforcement is via the TypeScript compiler itself."

**Directive of option 1**

- Said: "tsconfig sets "strict": true at the root, enabling the full strict family (strictNullChecks, noImplicitAny, strictFunctionTypes, strictBindCallApply and the rest)."
- Says: "The compiler runs with the full strict family (strictNullChecks, noImplicitAny, strictFunctionTypes, strictBindCallApply and the rest)." "Before TypeScript 6.0 tsconfig sets "strict": true at the root." "From TypeScript 6.0 strict is on by default, so a tsconfig without the line conforms and only "strict": false or a disabled flag of the family does not."

**Remediation of option 1**

- Said: "Set "strict": true at the root of tsconfig, and fix the type errors that surface (implicit any, possibly-null values used without a check) rather than disabling individual strict flags to suppress them."
- Says: "Set "strict": true at the root of tsconfig (from TypeScript 6.0 removing "strict": false is enough), and fix the type errors that surface (implicit any, possibly-null values used without a check) rather than disabling individual strict flags to suppress them."

**Directive of violating option**

- Said: "the compiler runs with strict mode off, or with individual strict flags such as strictNullChecks or noImplicitAny disabled, rather than enabling the full strict family and keeping it on"
- Says: "the compiler runs with strict mode off ("strict": false, or no strict line before TypeScript 6.0), or with individual strict flags such as strictNullChecks or noImplicitAny disabled, rather than enabling the full strict family and keeping it on"

**Sources**

- Said: nothing on this.
- Says: "TypeScript 6.0 release notes: strict is true by default <https://www.typescriptlang.org/docs/handbook/release-notes/typescript-6-0.html>"

### JAVASCRIPT-NEXT-DUAL-API-1

**Qualifies**

- Said: "Enforced by an ESLint no-restricted-imports / no-restricted-globals rule that forbids the raw fetch global (and direct fetch usage) in client components, routing client-side calls through the two sanctioned helpers; the server-only helper additionally imports the server-only package so any client-bundle import of it is a build-time error."
- Says: "Enforced by an ESLint no-restricted-globals rule that forbids the raw fetch global in client components, routing client-side calls through the shared client helper (no-restricted-imports covers imports only, so it can keep a module out of client files but cannot stop the global); the server-only helper additionally imports the server-only package so any client-bundle import of it is a build-time error."

**Why**

- Said: "On the client, there is no framework-level fetch deduplication or caching, so a raw fetch call re-derives credentials, base URLs, and error handling at every call site; centralizing those concerns in a shared client helper is what avoids the drift and the leaked-secret/broken-auth failure modes." "On the server, this tradeoff does not hold: Next.js extends fetch itself with automatic request memoization and caching for Server Components, route handlers, and other server-side rendering paths, so direct fetch() there is the documented, idiomatic default rather than an anti-pattern." "Forcing every server-side fetch through a shared helper fights the framework's built-in deduplication for no corresponding benefit."
- Says: "On the client, a raw fetch call re-derives credentials, base URLs, and error handling at every call site; centralizing those concerns in a shared client helper is what avoids the drift and the leaked-secret/broken-auth failure modes." "On the server, this tradeoff does not hold: Next.js documents direct fetch() in Server Components, and identical GET requests are memoized within one server render pass." "Two limits apply: the memoization does not cover route handlers, and from Next.js 15 a fetch is not cached unless the code asks for it."

**Directive of option 1**

- Said: nothing on this.
- Says: "A data library such as SWR or React Query whose fetcher is that helper conforms, and so does a client component that reads with use() a promise a Server Component passed to it." "Such a fetch is not cached unless the code asks for it."

**Why of option 1**

- Said: "Client-side code doesn't get Next's automatic fetch memoization/caching, so centralizing credentials, base URLs, and error handling in one client helper avoids re-deriving those rules at every call site." "Server Components get equivalent caching and dedup for free from Next's extended fetch, so forcing every server-side fetch through a shared helper adds indirection without the benefit that justifies it on the client."
- Says: "Centralizing credentials, base URLs, and error handling in one client helper avoids re-deriving those rules at every call site." "Server Components run in one trusted context and Next.js memoizes identical GET requests within a render, so forcing every server-side fetch through a shared helper adds indirection without the benefit that justifies it on the client."

**Sources**

- Said: nothing on this.
- Says: "Next.js: Fetching data in Server Components and Client Components <https://nextjs.org/docs/app/getting-started/fetching-data>" "Next.js: fetch (memoization and caching) <https://nextjs.org/docs/app/api-reference/functions/fetch>"

### JAVASCRIPT-TESTING-DETERMINISTIC-1

**Qualifies**

- Said: "The actual determinism contract (fake timers via jest.useFakeTimers(), seeded/mocked Math.random(), no real I/O) is enforced by code review and by the jest.useFakeTimers() API itself being present in the test (there being no lint rule that flags a *missing* fake-timer call or a live network request in a unit test)."
- Says: "The actual determinism contract (fake timers via jest.useFakeTimers() or vi.useFakeTimers() in Vitest, seeded/mocked Math.random(), no real I/O) is enforced by code review and by the fake timer API itself being present in the test (there being no lint rule that flags a *missing* fake-timer call or a live network request in a unit test)."

**Directive of option 1**

- Said: "Unit tests call jest.useFakeTimers() (optionally with a fixed { now } anchor to avoid epoch-0 side effects) whenever the module under test references Date, setTimeout, setInterval or setImmediate. jest.useRealTimers() is called in afterEach to prevent timer-fake leakage across tests." "Math.random() calls in the module under test are replaced by a jest.spyOn(Math, 'random').mockReturnValue(fixed) when the test needs deterministic random output." "The eslint-plugin-jest rules expect-expect and no-conditional-expect (both in the recommended config) are configured at error severity."
- Says: "Unit tests call jest.useFakeTimers() (vi.useFakeTimers() in Vitest) whenever the result under test depends on Date, setTimeout, setInterval or setImmediate." "They set a fixed date when the result depends on the date, because the fake clock starts at the real one." "Waiting for an asynchronous result with waitFor or a findBy query, as Testing Library documents it, conforms. jest.useRealTimers() (vi.useRealTimers() in Vitest) is called in afterEach to prevent timer-fake leakage across tests." "Math.random() calls in the module under test are replaced by a fixed value, such as jest.spyOn(Math, 'random').mockReturnValue(fixed), when the test needs deterministic random output." "In a Jest project the eslint-plugin-jest rules expect-expect and no-conditional-expect are configured at error severity (the recommended config only warns for expect-expect)."

**Remediation of option 1**

- Said: "Add jest.useFakeTimers() (with a fixed now anchor) to this test if the module under test reads Date, setTimeout, setInterval or setImmediate, and call jest.useRealTimers() in afterEach." "Remove any real network call or busy-wait from the unit test."
- Says: "Add jest.useFakeTimers() (vi.useFakeTimers() in Vitest) to this test, with a fixed date if the result depends on the date, and restore the real timers in afterEach." "Remove any real network call or fixed sleep from the unit test and wait for an asynchronous result with waitFor or a findBy query."

**Label of violating option**

- Said: "Tests use real timers; time-dependent code is tested with real waits or waitFor helpers"
- Says: "Time-dependent code is tested with fixed sleeps on the real clock"

**Directive of violating option**

- Said: "Tests do not use fake timers; time-dependent assertions use waitFor / sleep helpers that busy-wait for up to a timeout." "Network calls may be live in integration tests."
- Says: "Unit tests check time-dependent code on the real clock with fixed sleeps (await a setTimeout of a guessed length, then assert), depend on the current date or a random value without fixing it or make live network calls." "Waiting for an asynchronous result with waitFor or a findBy query is not this."

**Sources**

- Said: "eslint-plugin-jest: expect-expect rule (recommended) <https://github.com/jest-community/eslint-plugin-jest/blob/main/README.md>"
- Says: "Vitest: Mocking timers <https://vitest.dev/guide/mocking/timers>" "Testing Library: Async methods (findBy and waitFor) <https://testing-library.com/docs/dom-testing-library/api-async/>" "eslint-plugin-jest: expect-expect rule (a warning in the recommended config) <https://github.com/jest-community/eslint-plugin-jest/blob/main/README.md>"

### JAVASCRIPT-REACT-RULES-OF-HOOKS-1

**Qualifies**

- Said: nothing on this.
- Says: "The rule allows the use API in conditions and loops."

**Directive of option 1**

- Said: "Hooks are never called inside conditionals, loops, nested functions or after an early return."
- Says: "Hooks are never called inside conditionals, loops, nested functions, try/catch/finally blocks or after an early return." "The use API (React 19 and later) is the one exception: it may be called inside conditionals and loops, but not inside a try/catch block."

**Remediation of option 1**

- Said: nothing on this.
- Says: "A call to use may stay in a condition or a loop, but move it out of a try/catch block."

**Directive of violating option**

- Said: "hooks may be called conditionally or inside loops and branches when the component only needs the state in some cases, rather than always calling every hook unconditionally at the top level in a fixed order"
- Says: "hooks may be called conditionally or inside loops and branches when the component only needs the state in some cases, rather than always calling every hook other than use unconditionally at the top level in a fixed order"

**Sources**

- Said: nothing on this.
- Says: "React docs: use <https://react.dev/reference/react/use>"

### JAVASCRIPT-NO-VAR-1

**Qualifies**

- Said: "Enforced by the ESLint no-var rule, which fails the lint step on any var declaration."
- Says: "Enforced by the ESLint no-var rule, which fails the lint step on any var declaration other than an ambient one inside declare global in TypeScript."

**Why**

- Said: "Continuing to use var because it still works trades a structural guarantee for nothing: there is no capability var has that let lacks, and every var in a loop or a conditional block reintroduces the function-scope-and-hoisting footguns the block-scoped forms were designed to eliminate, with the bug surfacing as a stale captured value rather than a compile error."
- Says: "Continuing to use var because it still works trades a structural guarantee for nothing: outside ambient global declarations in TypeScript there is no capability var has that let lacks, and every var in a loop or a conditional block reintroduces the function-scope-and-hoisting footguns the block-scoped forms were designed to eliminate, with the bug surfacing as a stale captured value rather than a compile error."

**Directive of option 1**

- Said: nothing on this.
- Says: "The one exception is a var inside declare global in TypeScript, which only gives a property of globalThis its type (a cached database client, for example)."

**Why of violating option**

- Said: "There is no capability var has that let lacks; allowing it trades a structural block-scoping guarantee for backward compatibility at the cost of the footguns the block-scoped forms were designed to eliminate."
- Says: "Outside ambient global declarations in TypeScript there is no capability var has that let lacks; allowing it trades a structural block-scoping guarantee for backward compatibility at the cost of the footguns the block-scoped forms were designed to eliminate."

### JAVASCRIPT-VUE-SCOPED-STYLES-1

**Why**

- Said: "Using a strict naming convention (e.g., BEM) can reduce conflicts, but it is verbose and requires discipline." "Scoped styles make this automatic and safe." "The only exception is global styles (app-wide resets, typography, theme colors) which live in global stylesheets, not in component <style> tags."
- Says: "The scoped attribute and CSS modules make the scoping automatic." "A strict naming convention such as BEM or a styling library also scopes the styles, and the Vue style guide accepts each of them." "Global styles (app-wide resets, typography, theme colors) live in global stylesheets or in the top-level App and layout components."

**Directive of option 1**

- Said: "Each component's <style> tag includes the scoped attribute, so CSS rules apply only to that component."
- Says: "Each component's styles apply only to that component: through the scoped attribute, CSS modules, a class convention such as BEM or a library such as a utility framework." "Styles of the top-level App component and of layout components may be global." "A component library uses a class convention rather than the scoped attribute."

**Remediation of option 1**

- Said: "Add the scoped attribute to the component's style block so its CSS rules apply only to that component, and move any rule meant to apply globally (resets, typography, theme) into a separate global stylesheet."
- Says: "Scope the component's styles (add the scoped attribute to its style block, or use the CSS modules or class convention the project already has), and move any rule meant to apply globally (resets, typography, theme) into a separate global stylesheet."

**Label of violating option**

- Said: "Use global CSS for component styles"
- Says: "Component styles without any scoping"

**Directive of violating option**

- Said: "Component styles are written in global CSS files." "CSS classes may conflict if different components use the same class names."
- Says: "Component styles are written as global CSS with plain class names and nothing that scopes them: no scoped attribute, no CSS modules, no class convention and no styling library." "CSS classes conflict if different components use the same class names."

**Sources**

- Said: "Vue.js Style Guide Priority A: Component-Scoped Styling <https://vuejs.org/style-guide/rules-essential#component-style-scoping>"
- Says: "Vue.js Style Guide Priority A: Use component-scoped styling <https://vuejs.org/style-guide/rules-essential#use-component-scoped-styling>"

### JAVASCRIPT-VUE-COMPUTED-OVER-METHODS-1

**Directive of option 1**

- Said: "Methods are used for event handlers or actions with side effects (API calls, mutations), not for deriving state."
- Says: "Methods are used for event handlers and for actions with side effects (API calls, mutations)." "A method also conforms where a computed property cannot do the work: a value that takes an argument (one per item of a nested v-for) or one that must not be cached."

**Directive of violating option**

- Said: "Derived values are computed using methods." "The method is called from the template and recomputes every time it is invoked."
- Says: "Derived values that a computed property could hold are computed using methods." "The method takes no argument and has no reason to skip the cache, is called from the template and recomputes every time it is invoked."

**Why of violating option**

- Said: "Calling the same method twice in a template runs the transformation twice; in a list render, it runs once per row per render cycle."
- Says: "Calling the same method twice in a template runs the transformation twice."

**Sources**

- Said: nothing on this.
- Says: "Vue.js: List Rendering: a method where a computed property is not feasible <https://vuejs.org/guide/essentials/list.html>"

### JAVASCRIPT-VUE-PROPS-DOWN-EVENTS-UP-1

**Label of option 1**

- Said: "Props down; events up; no direct method calls or shared mutable state"
- Says: "Props down; events up; no method call a prop or an event can express and no shared mutable state"

**Directive of option 1**

- Said: "Shared state is managed in a store (Pinia) or passed via provide/inject." "Direct parent-to-child method calls (via template refs, .value.$refs, etc.) and co-mutation of state between parent and child are forbidden."
- Says: "Shared state is managed in a store (Pinia) or passed via provide/inject. v-model with defineModel() (Vue 3.4 and later) is a prop and an event, so a child that assigns to its model conforms." "A parent calls a method of a child through a template ref only when props and events cannot express it (focus a field, open a dialog), and only a method the child offers with defineExpose." "A child never changes a prop or an object it received as a prop, and parent and child never change the same state object."

**Remediation of option 1**

- Said: "Replace the direct parent-to-child method call (via a template ref) or shared mutable state object with props flowing down from the parent and an emitted event flowing back up from the child."
- Says: "Replace the parent-to-child method call that a prop or an event can express, or the shared mutable state object with props flowing down from the parent and an emitted event flowing back up from the child."

**Directive of violating option**

- Said: "Parent components call child methods directly via template refs."
- Says: "Parent components call child methods via template refs where a prop or an event would do."

**Sources**

- Said: nothing on this.
- Says: "Vue.js: Component v-model (defineModel) <https://vuejs.org/guide/components/v-model.html>" "Vue.js: Template Refs (component refs only when absolutely needed) <https://vuejs.org/guide/essentials/template-refs.html>"

### JAVASCRIPT-ANGULAR-SUBSCRIPTION-CLEANUP-1

**Title**

- Said: "Observable subscriptions are cleaned up using takeUntilDestroyed or the async pipe"
- Says: "Observable subscriptions are ended when the component is destroyed"

**Why**

- Said: "Modern Angular provides two reliable patterns: the takeUntilDestroyed operator (Angular 16+), which automatically terminates the subscription when the component is destroyed; and the async pipe in the template, which subscribes and unsubscribes automatically." "Both are implicit, automatic and guaranteed." "The rule is: Observable chains should use takeUntilDestroyed to terminate them automatically, or the subscription should live in a template via the async pipe." "Manual .subscribe() calls without cleanup in ngOnDestroy are forbidden."
- Says: "Modern Angular provides three automatic patterns: the takeUntilDestroyed operator (Angular 16+), which terminates the subscription when the component is destroyed; the async pipe in the template, which subscribes and unsubscribes by itself; and toSignal, which unsubscribes when the component or service that called it is destroyed." "The rule is: every subscription ends with its component, best through one of the three." "A manual .subscribe() that nothing ends is forbidden."

**Label of option 1**

- Said: "Observable subscriptions are cleaned up using takeUntilDestroyed or the async pipe"
- Says: "Observable subscriptions are ended when the component is destroyed"

**Directive of option 1**

- Said: "Observable subscriptions are terminated automatically using one of two patterns: (1) the takeUntilDestroyed() operator, which pipes into an Observable chain and terminates the subscription when the component is destroyed or (2) the async pipe in the template, which subscribes and unsubscribes automatically." "Manual .subscribe() without cleanup in ngOnDestroy is forbidden." "If a subscription must be handled manually (rare cases), ngOnDestroy must unsubscribe from every subscription created in the component."
- Says: "Observable subscriptions are terminated automatically using one of three patterns: (1) the takeUntilDestroyed() operator, which pipes into an Observable chain and terminates the subscription when the component is destroyed, (2) the async pipe in the template, which subscribes and unsubscribes automatically or (3) toSignal(), which unsubscribes when the component or service that called it is destroyed." "A subscription that is handled manually conforms when ngOnDestroy (or DestroyRef.onDestroy) unsubscribes from it." "Angular's pages show only the automatic ways: that cleaning up by hand is enough is this library's own reading." "A manual .subscribe() that nothing ends is forbidden." "An HttpClient request usually completes by itself, so a missing cleanup there is a low risk, although ending it is still recommended."

**Why of option 1**

- Said: "takeUntilDestroyed and the async pipe guarantee cleanup and prevent memory leaks, dangling listeners and surprising behavior after component destruction."
- Says: "takeUntilDestroyed, the async pipe and toSignal guarantee cleanup and prevent memory leaks, dangling listeners and surprising behavior after component destruction."

**Remediation of option 1**

- Said: "Add the takeUntilDestroyed() operator to the Observable chain, or replace the manual .subscribe() call with the async pipe in the template, instead of leaving the subscription to run past the component's lifetime." "Remove any now-redundant manual .unsubscribe() call in ngOnDestroy()."
- Says: "Add the takeUntilDestroyed() operator to the Observable chain, or replace the manual .subscribe() call with toSignal() or the async pipe in the template, instead of leaving the subscription to run past the component's lifetime."

**Label of violating option**

- Said: "Manual subscribe and unsubscribe as the standard pattern"
- Says: "Subscriptions without any cleanup"

**Directive of violating option**

- Said: "Observable subscriptions are handled by manual .subscribe() calls as the predominant pattern: each Subscription is stored in a field and cleaned up by calling .unsubscribe() in ngOnDestroy(), instead of using takeUntilDestroyed() or the async pipe"
- Says: "Observable subscriptions are opened with .subscribe() and nothing ends them when the component is destroyed: no takeUntilDestroyed(), no async pipe, no toSignal() and no unsubscribe in ngOnDestroy()"

**Why of violating option**

- Said: "Manually tracking subscriptions in fields and unsubscribing in ngOnDestroy is error-prone: the cleanup hook is easy to forget when adding a new subscription, and a subscription that is active longer than needed fires handlers on a destroyed component, producing 'ExpressionChangedAfterItHasBeenChecked' errors, memory leaks and duplicate event listeners." "The manual pattern is also more verbose and requires the developer to remember the cleanup obligation at every new subscribe call." "A rare manual case is acceptable; manual subscribe and unsubscribe as the codebase's usual approach is not."
- Says: "A subscription that nothing ends stays active after its component is destroyed: its callback keeps running on a component that is no longer shown, and each time the component is created again one more subscription is added." "The result is memory leaks, duplicate event listeners and errors from code that touches a destroyed component."

**Sources**

- Said: nothing on this.
- Says: "Angular: RxJS interop with signals (toSignal unsubscribes automatically) <https://angular.dev/ecosystem/rxjs-interop>" "Angular: Making HTTP requests (completion and cleanup of HttpClient subscriptions) <https://angular.dev/guide/http/making-requests>"

### JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1

**Why**

- Said: "Angular's default change detection runs a check on every component in the tree whenever any asynchronous event fires (timers, network requests, user input)." "With OnPush, a component's view only re-renders if its input @Input() properties change by reference or if change detection is explicitly triggered." "The decision is: all new components default to changeDetection: ChangeDetectionStrategy.OnPush, and only explicitly switch to Default when the component structure genuinely cannot use OnPush (a rare case)."
- Says: "OnPush is Angular's default strategy from version 22." "Before that the default was the strategy now named Eager, which runs a check on every component in the tree whenever any asynchronous event fires (timers, network requests, user input)." "With OnPush, a component's view is checked only when an input changes by reference, an event is handled in the component or one of its children, a signal its template reads changes or a check is requested explicitly." "The decision is: all new components use OnPush, which needs the line changeDetection: ChangeDetectionStrategy.OnPush only before Angular 22, and a component switches to Eager (named Default before Angular 22) only when its structure genuinely cannot use OnPush (a rare case)."

**Directive of option 1**

- Said: "All new components set changeDetection: ChangeDetectionStrategy.OnPush." "A component re-renders only when its @Input() properties change by reference, or when change detection is explicitly triggered via ChangeDetectorRef.markForCheck() or ChangeDetectorRef.detectChanges()." "Components that handle async data (subscriptions, timers) do so with the async pipe or by explicitly triggering change detection after the update arrives." "Switching a component to Default change detection requires documented justification, and the decision is reviewed during code review."
- Says: "All new components use OnPush change detection." "Before Angular 22 each sets changeDetection: ChangeDetectionStrategy.OnPush." "From Angular 22 OnPush is the default, so a component without the line conforms." "A component re-renders only when an input changes by reference, when an event is handled in it or in one of its children, when a signal read in its template changes or when change detection is explicitly triggered via ChangeDetectorRef.markForCheck() or ChangeDetectorRef.detectChanges()." "Components that handle async data (subscriptions, timers) do so with a signal, with the async pipe or by explicitly triggering change detection after the update arrives." "Switching a component to ChangeDetectionStrategy.Eager (named Default before Angular 22) requires documented justification, and the decision is reviewed during code review."

**Remediation of option 1**

- Said: "Add changeDetection: ChangeDetectionStrategy.OnPush to the component, and confirm its inputs are only ever replaced by reference (not mutated in place) so change detection still fires when they update."
- Says: "Add changeDetection: ChangeDetectionStrategy.OnPush to the component (from Angular 22 remove the line that sets Eager or Default instead), and confirm its inputs are only ever replaced by reference (not mutated in place) so change detection still fires when they update."

**Label of option 2**

- Said: "Default change detection"
- Says: "Eager change detection"

**Directive of option 2**

- Said: "components use Angular's Default change detection strategy, re-rendering whenever any change is detected in the component tree."
- Says: "components set Angular's Eager change detection strategy (named Default before Angular 22, where it was also what a component without the line had), re-rendering whenever any change is detected in the component tree."

**Why of option 2**

- Said: "Default change detection re-runs a check on every component in the tree whenever any asynchronous event fires, so every timer, network request, and user input anywhere in the app triggers checks across the entire tree."
- Says: "Eager change detection re-runs a check on every component in the tree whenever any asynchronous event fires, so every timer, network request, and user input anywhere in the app triggers checks across the entire tree."

### JAVASCRIPT-ANGULAR-STANDALONE-COMPONENTS-1

**Why**

- Said: "Both are supported ways to organize an Angular app, and the right one follows from the Angular version the project targets and the codebase it already has, not from a presumed winner." "Standalone components (Angular 14+) declare their own dependencies in an imports array, so a component's dependencies are explicit and co-located, missing ones surface at build time, tree-shaking and lazy loading are more predictable, and no NgModule wrapper is needed; this is the natural fit for new apps on modern Angular."
- Says: "Both are supported ways to organize an Angular app." "The Angular team recommends standalone components for all new code, and a codebase that is already built on NgModules may stay as it is." "Standalone components (Angular 14+, the default from Angular 19) declare their own dependencies in an imports array, so a component's dependencies are explicit and co-located, missing ones surface at build time, tree-shaking and lazy loading are more predictable, and no NgModule wrapper is needed; this is the natural fit for new apps on modern Angular."

**Directive of option 1**

- Said: "Components use standalone: true with explicit imports arrays listing their dependencies (pipes, directives, other components)."
- Says: "Components are standalone with explicit imports arrays listing their dependencies (pipes, directives, other components)." "From Angular 19 a component is standalone by default and needs no line." "Before Angular 19 it sets standalone: true."

**Remediation of option 1**

- Said: "Set standalone: true on the component and add an explicit imports array listing the pipes, directives and components it actually uses, removing it from any NgModule's declarations array."
- Says: "Remove standalone: false from the component (before Angular 19 set standalone: true) and add an explicit imports array listing the pipes, directives and components it actually uses, removing it from any NgModule's declarations array."

**Remediation of option 2**

- Said: "Remove standalone: true from the component and declare it in an NgModule instead, letting its dependencies resolve transitively through the module's own imports rather than a per-component imports array."
- Says: "Set standalone: false on the component (before Angular 19 remove standalone: true) and declare it in an NgModule, letting its dependencies resolve transitively through the module's own imports rather than a per-component imports array."

**Sources**

- Said: "Angular: Anatomy of components (standalone: true) <https://angular.dev/guide/components/anatomy-of-components>"
- Says: "Angular: Anatomy of components (standalone is the default from version 19) <https://angular.dev/guide/components>" "Angular: NgModules (the team recommends standalone components for new code) <https://angular.dev/guide/ngmodules/overview>"

### JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1

**Title**

- Said: "Templates are simple and logic-free; complex conditions and computations live in the component"
- Says: "Templates hold only short expressions; complex conditions and computations live in the component"

**Why**

- Said: "When logic lives in the template (nested *ngIf statements, ternary operators, method calls, complex expressions), the template becomes difficult to read, expensive to test (templates cannot be unit-tested the way component classes can), and fragile (a template change can have unexpected side effects)." "The correct pattern is to compute values in the component class and expose them as simple properties or methods; the template uses property bindings, *ngIf on simple conditions, and *ngFor on arrays, nothing more." "If a derived value is needed multiple times, store it in a component property." "The rule is: avoid logic in templates." "Any condition more complex than a single boolean property, any computation beyond accessing a property or calling a zero-argument getter, and any method call with side effects belong in the component class, not the template."
- Says: "When complex logic lives in the template (nested conditions, chained operators, method calls with side effects), the template becomes difficult to read, expensive to test (templates cannot be unit-tested the way component classes can), and fragile (a template change can have unexpected side effects)." "The Angular style guide keeps relatively straightforward logic in template expressions and moves it to the component when it becomes complex; it sets no fixed limit." "The template uses property bindings, @if and @for (*ngIf and *ngFor in versions without them) and short expressions." "If a derived value is needed multiple times, store it in a computed signal or a component property." "The rule is: keep complex logic out of templates." "A condition that chains several operators or a computation that takes effort to read belongs in the component class, not the template." "So does any method call with side effects."

**Label of option 1**

- Said: "Templates are simple and logic-free; complex conditions and computations live in the component"
- Says: "Templates hold only short expressions; complex conditions and computations live in the component"

**Directive of option 1**

- Said: "Templates contain only simple property bindings, *ngIf on single boolean conditions and *ngFor on arrays." "Complex conditions (AND/OR chains, ternary operators, comparisons), computations, method calls with side effects and derived values are moved to the component class and exposed as properties or getter methods." "A template that contains logic beyond simple bindings and single conditions is refactored to move the logic to the component."
- Says: "Templates contain property bindings, @if and @for (*ngIf and *ngFor in versions without them) and short expressions, such as one comparison or one ternary." "Conditions that chain several operators, computations that take effort to read, method calls with side effects and derived values used more than once are moved to the component class and exposed as a computed signal, a property or a getter."

**Remediation of option 1**

- Said: "Move the inline conditional, computation or method call currently in the template into a component property or method and have the template bind to that simple property instead of evaluating logic itself." "Verify by confirming the template contains only property bindings, single-condition *ngIf and *ngFor, with no ternaries, AND/OR chains or method calls with side effects."
- Says: "Move the chained condition, computation or method call with side effects currently in the template into a computed signal, a property or a method of the component and have the template read that value." "Verify by confirming the template contains only bindings, @if and @for (*ngIf and *ngFor in versions without them) and expressions a reader takes in at a glance."

**Label of option 2**

- Said: "Logic inline in templates"
- Says: "Complex logic inline in templates"

**Directive of option 2**

- Said: "templates contain conditionals, method calls, computations and complex logic expressions inline, without moving them to component properties or methods"
- Says: "templates contain chained conditions, method calls with side effects, computations and complex logic expressions inline, without moving them to component properties or methods"

**Why of option 2**

- Said: "Ternary operators, AND/OR chains, and method calls with side effects scattered through the template become difficult to read and fragile to change: a template change can have unexpected side effects because the logic is mixed with the rendering declarations rather than isolated in a testable component property."
- Says: "Nested ternary operators, AND/OR chains, and method calls with side effects scattered through the template become difficult to read and fragile to change: a template change can have unexpected side effects because the logic is mixed with the rendering declarations rather than isolated in a testable component property."

**Sources**

- Said: nothing on this.
- Says: "Angular API: NgIf (deprecated since version 20, use @if) <https://angular.dev/api/common/NgIf>"

### JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1

**Why**

- Said: "The same applies to action payloads, which flow through the same machinery."
- Says: "The same applies to an action that reaches a reducer, because it flows through the same machinery."

**Directive of option 1**

- Said: "The state tree and all action payloads contain only plain serializable values: primitives, plain objects and arrays."
- Says: "The state tree and every action that reaches a reducer contain only plain serializable values: primitives, plain objects and arrays." "An action that a middleware intercepts and stops before the reducers may carry another value." "Where a library needs an exception, it is named through ignoredActions, ignoredActionPaths or ignoredPaths and the check stays on."

**Directive of option 2**

- Said: "non-serializable values such as Dates, class instances, Maps or Promises are stored directly in the state tree or action payloads when convenient, rather than keeping only plain serializable projections in the store"
- Says: "non-serializable values such as Dates, class instances, Maps or Promises are stored directly in the state tree or in actions that reach the reducers when convenient, rather than keeping only plain serializable projections in the store"

### JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1

**Why**

- Said: "This is an authorization bypass that is invisible: the component is in memory, rendering is underway, and only after initialization does the check run and redirect away." "The rule is: all protected routes must have a canActivate guard; checking authorization inside a component is forbidden."
- Says: "Protected views and their data requests start before the check has run." "A guard is code in the browser, and the user of the browser can change it." "It controls navigation and never replaces the check on the server, which has to authorize every request behind the route." "The rule is: all protected routes must have a canActivate guard, checking authorization inside a component is forbidden and the server authorizes each request on its own."

**Directive of option 1**

- Said: "Components do not check authorization in ngOnInit or component methods; the guard is the sole authorization boundary."
- Says: "Components do not check authorization in ngOnInit or component methods." "The guard only controls navigation in the browser and is never the sole access control: the server authorizes every request behind the route."

**Why of option 1**

- Said: "Route guards authorize at the boundary before the component instantiates, preventing partial renders and wasted initialization for unauthorized users."
- Says: "Route guards decide before the component instantiates, preventing partial renders and wasted initialization for unauthorized users." "They do not protect the data: the server authorizes each request."

**Remediation of option 1**

- Said: nothing on this.
- Says: "Then send the requests behind the route to the server as that user and confirm the server refuses them, because a guard in the browser can be bypassed."

### JAVASCRIPT-ANGULAR-DI-CONSTRUCTOR-OR-INJECT-1

**Why**

- Said: nothing on this.
- Says: "A provider factory is not that pattern: the Angular guide itself calls new inside a factory, where the container runs it and owns the instance."

**Directive of option 1**

- Said: nothing on this.
- Says: "A provider factory (useFactory, or the factory option of @Service from Angular 22) may call 'new', because the container runs it and owns the instance."

**Remediation of option 1**

- Said: "Register the service with providedIn: 'root' (or the appropriate provider) instead of constructing it directly."
- Says: "Register the service with @Service() (Angular 22 and later), with providedIn: 'root' or with the appropriate provider instead of constructing it directly."

**Directive of violating option**

- Said: "services are instantiated manually using the 'new' keyword where needed, rather than relying on dependency injection"
- Says: "services are instantiated manually using the 'new' keyword where needed (outside a provider factory), rather than relying on dependency injection"

### JAVASCRIPT-ANGULAR-TYPED-HTTPCLIENT-1

**Why**

- Said: "A component that needs data calls a service method that returns an Observable; the service handles the HTTP request, response parsing and error translation."
- Says: "A component that needs data calls a service that returns an Observable or, for a read, an httpResource; the service handles the HTTP request, response parsing and error translation."

**Directive of option 1**

- Said: "Services inject HttpClient, define methods that call it (with proper return types and error handling) and expose Observables of typed domain objects to components." "A component that needs to fetch data injects a data service and subscribes to its Observable, or uses the async pipe."
- Says: "Services inject HttpClient, define methods that call it (with proper return types and error handling) and expose typed domain objects to components, as Observables or, for reads, as an httpResource (stable from Angular 22)." "The type argument of a request is an assertion that nothing checks at runtime." "A component that needs to fetch data injects a data service and reads its httpResource, uses the async pipe or subscribes to its Observable."

**Remediation of option 1**

- Said: "Move the direct HttpClient call out of the component and into a typed service method that returns an Observable of a typed domain object, and have the component call the service instead."
- Says: "Move the direct HttpClient call out of the component and into a typed service that returns an Observable or, for a read, an httpResource (stable from Angular 22) of a typed domain object, and have the component call the service instead."

**Sources**

- Said: nothing on this.
- Says: "Angular: Reactive data fetching with httpResource (for reads, not for mutations) <https://angular.dev/guide/http/http-resource>"

### JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1

**Title**

- Said: "App Router pages are organized into route groups by access tier, but auth is enforced in middleware/data layer, not by folder placement"
- Says: "App Router pages are organized into route groups by access tier, but auth is enforced in the data layer, not by folder placement"

**Why**

- Said: "The structural guarantee has to come from enforcement that runs on every matching request regardless of file placement: middleware.ts matching the relevant path patterns, and/or an explicit session/auth check in the page's data-fetching layer (the server component or loader itself)." "Route groups organize; middleware and data-layer checks enforce."
- Says: "The guarantee has to come from a session and permission check close to the data, in the data access layer or in the page's server component, which runs wherever the file sits." "A proxy.ts (middleware.ts before Next.js 16) can redirect early, but Next.js says that it should not be the only line of defense." "Route groups organize; checks in the data layer enforce."

**Label of option 1**

- Said: "App Router pages are grouped by access tier, with auth enforced in middleware/data layer"
- Says: "App Router pages are grouped by access tier, with auth enforced in the data layer"

**Directive of option 1**

- Said: "Whatever the grouping, actual authorization is enforced independently of file placement: via middleware.ts matching the relevant route patterns, and/or an explicit session/auth check inside the page's server component or data-loading function."
- Says: "Whatever the grouping, actual authorization is enforced independently of file placement: by a session and permission check in the data access layer or in the page's server component." "A proxy.ts (middleware.ts before Next.js 16) that matches the route patterns may redirect early and never replaces that check."

**Why of option 1**

- Said: "Route groups in App Router are how layout composition is opt-in, but only middleware and explicit data-layer checks that run on every matching request give an actual authorization guarantee; folder placement alone is bypassable and gives no compile-time or runtime signal that a page is protected."
- Says: "Route groups in App Router are how layout composition is opt-in, but only an explicit check close to the data gives an actual authorization guarantee: a proxy may redirect early and is not enough alone, and folder placement alone is bypassable and gives no compile-time or runtime signal that a page is protected."

**Remediation of option 1**

- Said: "Move this page under the route group matching its access tier (for example app/(authenticated)/... for pages that require a logged-in user), and add or confirm an explicit auth check in middleware or the data layer rather than relying on folder placement alone to keep it protected." "Verify by requesting the page's URL directly as an unauthenticated user and confirming middleware or the data layer rejects it, not just the route group's naming convention."
- Says: "Move this page under the route group matching its access tier (for example app/(authenticated)/... for pages that require a logged-in user), and add or confirm an explicit auth check in the data layer rather than relying on folder placement alone to keep it protected." "Verify by requesting the page's URL directly as an unauthenticated user and confirming that the check in the data layer rejects it, not only a redirect in the proxy or the route group's naming convention."

**Directive of option 2**

- Said: "pages live anywhere under app/ that is convenient at the time, with no route-group convention signaling access tier and with folder placement (rather than middleware or an explicit data-layer check) treated as the mechanism that keeps a page from rendering unauthenticated"
- Says: "pages live anywhere under app/ that is convenient at the time, with no route-group convention signaling access tier and with folder placement (rather than an explicit check in the data layer) treated as the mechanism that keeps a page from rendering unauthenticated"

**Why of option 2**

- Said: "Without middleware or an explicit session check in the data-fetching layer, a misplaced or bypassed page renders unauthenticated with no error, and the bug surfaces in production on whichever page slipped through rather than at compile time or in code review."
- Says: "Without an explicit session check in the data-fetching layer, a misplaced or bypassed page renders unauthenticated with no error, and the bug surfaces in production on whichever page slipped through rather than at compile time or in code review."

**Sources**

- Said: nothing on this.
- Says: "Next.js: Authentication (the proxy is not the only line of defense, most checks belong close to the data source) <https://nextjs.org/docs/app/guides/authentication>" "Next.js: Upgrading to version 16 (middleware is renamed to proxy) <https://nextjs.org/docs/app/guides/upgrading/version-16>"

### JAVASCRIPT-TYPESCRIPT-NO-FLOATING-PROMISES-1

**Qualifies**

- Said: "Enforced by the type-aware @typescript-eslint/no-floating-promises rule (which requires parserOptions.project so the linter has type information), failing the lint step on any Promise-returning expression whose result is neither awaited, returned, nor passed to a handler."
- Says: "Enforced by the type-aware @typescript-eslint/no-floating-promises rule (which requires type information: parserOptions.projectService set to true from typescript-eslint 8, parserOptions.project before it; the rule is part of the recommendedTypeChecked config, not of the plain recommended one), failing the lint step on any Promise-returning expression whose result is neither awaited, returned, nor passed to a handler."

### JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1

**Label of violating option**

- Said: "The secret is correctly named without the public prefix, but client-side code attempts to read it anyway (reading as undefined at runtime)"
- Says: "The secret is correctly named without the public prefix, but client-side code attempts to read it anyway (reading as undefined or empty at runtime)"

**Directive of violating option**

- Said: "A secret environment variable is named without the bundler's public-exposure prefix (so the bundler does not inline it), but client-side code still attempts to read it via process.env or import.meta.env, receiving undefined at runtime rather than ever seeing the actual value."
- Says: "A secret environment variable is named without the bundler's public-exposure prefix (so the bundler does not inline it), but client-side code still attempts to read it via process.env or import.meta.env, receiving undefined or, in Next.js, an empty string at runtime rather than ever seeing the actual value."

**Why of violating option**

- Said: "This is not itself a secret-exposure defect (the un-prefixed naming already prevents the bundler from inlining the value, so the client-side read genuinely receives undefined and the secret is never shipped), but it is a sign of exactly the confusion that produces the real defect: a developer reaching for a value from client-side code without understanding the server/client boundary at all is one prefix-addition away from 'fixing' the undefined by adding the public prefix, which is when the actual exposure occurs."
- Says: "This is not itself a secret-exposure defect (the un-prefixed naming already prevents the bundler from inlining the value, so the client-side read receives undefined or an empty string and the secret is never shipped), but it is a sign of exactly the confusion that produces the real defect: a developer reaching for a value from client-side code without understanding the server/client boundary at all is one prefix-addition away from 'fixing' the missing value by adding the public prefix, which is when the actual exposure occurs."

**Sources**

- Said: "Create React App docs: Adding Custom Environment Variables: 'any other variables [besides NODE_ENV] are ignored..."
- Says: "Create React App docs (deprecated since February 2025): Adding Custom Environment Variables: 'any other variables [besides NODE_ENV] are ignored..."

### JAVASCRIPT-ASYNC-REJECTION-HANDLED-1

**Why**

- Said: "Error boundaries do not see it, because they only catch errors thrown while rendering."
- Says: "Error boundaries do not see it: they catch errors thrown while rendering and inside a transition started with the startTransition that useTransition returns, not in an event handler or other asynchronous code."

**Sources**

- Said: "React docs (legacy): Error Boundaries (error boundaries do not catch errors in event handlers or asynchronous code) <https://legacy.reactjs.org/docs/error-boundaries.html>"
- Says: "React docs: Error boundaries (they do not catch errors in event handlers or asynchronous code, apart from a transition) <https://react.dev/reference/react/Component#catching-rendering-errors-with-an-error-boundary>"

### JAVASCRIPT-REACT-EFFECT-CLEANUP-1

**Qualifies**

- Said: "No off-the-shelf linter rule reports a missing effect cleanup: the React Hooks plugin checks hook order and dependency arrays only."
- Says: "No off-the-shelf linter rule reports a missing effect cleanup: the React Hooks plugin has no rule for it."

**Why**

- Said: "React runs an effect after the component renders and runs it again whenever a dependency changes; in development it also mounts every component twice to expose exactly this fault."
- Says: "React runs an effect after the component renders and runs it again whenever a dependency changes; in development with Strict Mode on it also runs one extra setup and cleanup for every component to expose exactly this fault."

### JAVASCRIPT-REACT-FUNCTION-COMPONENTS-1

**Why**

- Said: "Both are supported ways to write React components, and the right one follows from the React version and codebase the project targets rather than from a presumed winner."
- Says: "Both are supported ways to write React components." "React recommends function components and does not recommend class components in new code, while a codebase that is already built on classes may stay as it is."

### UI-REACT-HOOKS-LINT-1

**Directive of option 1**

- Said: "The project's ESLint configuration enables `react-hooks/rules-of-hooks` and `react-hooks/exhaustive-deps` from `eslint-plugin-react-hooks` (its recommended preset turns on both) at error severity, and CI runs the lint step so a violation fails the build."
- Says: "The project's ESLint configuration enables `react-hooks/rules-of-hooks` and `react-hooks/exhaustive-deps` from `eslint-plugin-react-hooks` (its recommended preset turns on both, `exhaustive-deps` only as a warning) at error severity, and CI runs the lint step so a violation fails the build."

**Remediation of option 1**

- Said: "Install `eslint-plugin-react-hooks` as a development dependency and enable `react-hooks/rules-of-hooks` and `react-hooks/exhaustive-deps` at error severity in the project's ESLint configuration, either by extending the plugin's recommended preset or by listing the two rules."
- Says: "Install `eslint-plugin-react-hooks` as a development dependency and enable `react-hooks/rules-of-hooks` and `react-hooks/exhaustive-deps` at error severity in the project's ESLint configuration, either by listing the two rules or by extending the plugin's recommended preset and raising `react-hooks/exhaustive-deps`, which the preset only warns about, to an error."

### JAVASCRIPT-STRICT-EQUALITY-1

**Qualifies**

- Said: "Enforced by the ESLint eqeqeq rule (set to 'always', or 'smart' if intentional == null checks are sanctioned), which fails the lint step on any abstract-equality operator."
- Says: "Enforced by the ESLint eqeqeq rule (set to 'always', with the option { "null": "ignore" } if intentional == null checks are sanctioned;" "'smart' lets more through than this rule does), which fails the lint step on any abstract-equality operator."

### JAVASCRIPT-TESTING-NO-DISABLED-TESTS-1

**Qualifies**

- Said: nothing on this.
- Says: "The recommended config only warns for no-disabled-tests, so set that rule to error by hand."

**Why**

- Said: "The jest/no-disabled-tests rule (recommended config) makes disabled tests a lint error, so the author must either fix the test before committing or delete it with a tracked issue instead of silently burying it."
- Says: "The jest/no-disabled-tests rule only warns in the recommended config." "Set to error, it makes a disabled test a lint error, so the author must either fix the test before committing or delete it with a tracked issue instead of silently burying it."

**Sources**

- Said: "eslint-plugin-jest: no-disabled-tests rule (recommended) <https://github.com/jest-community/eslint-plugin-jest/blob/main/docs/rules/no-disabled-tests.md>"
- Says: "eslint-plugin-jest: no-disabled-tests rule (a warning in the recommended config) <https://github.com/jest-community/eslint-plugin-jest/blob/main/docs/rules/no-disabled-tests.md>"

### JAVASCRIPT-TESTING-UNIT-COLOCATION-1

**Qualifies**

- Said: "Enforced by Jest's default testMatch glob (**/__tests__/**/*.?([mc])[jt]s?(x) and **/?(*.)+(spec|test).?([mc])[jt]s?(x)) and Vitest's default include pattern (**/*.{test,spec}.?(c|m)[jt]s?(x))." "Conformance holds when test files follow the <source>.test.ts (or .spec.ts) naming pattern in the same directory as the source; it fails when tests live only in a remote top-level tests/ or __tests__/ tree that is disconnected from the source files."
- Says: "Supported, not enforced, by Jest's default testMatch glob (**/__tests__/**/*.?([mc])[jt]s?(x) and **/?(*.)+(spec|test).?([mc])[jt]s?(x)) and Vitest's default include pattern (**/*.{test,spec}.?(c|m)[jt]s?(x))." "They find a test in a separate tests/ or __tests__/ tree just as well, so no setting reports a test in another place and conformance is a matter of review: test files follow the <source>.test.ts (or .spec.ts) naming pattern in the same directory as the source."

### JAVASCRIPT-TESTING-INTEGRATION-LOCATION-1

**Why**

- Said: nothing on this.
- Says: "No test runner asks for this placement: it is this library's own recommendation." "Moving a file separates nothing by itself, because the default patterns of Jest and Vitest find tests in tests/integration/ too, until the unit-test run excludes that directory."

### JAVASCRIPT-TESTING-MOCK-AT-BOUNDARIES-1

**Why**

- Said: "Jest's own documentation demonstrates this principle with the axiosmock example: the external HTTP client is mocked so the test does not hit the real API; the in-process business logic is exercised through its real implementation." "Testing Library codifies the same idea as its primary guiding principle: tests that resemble real software usage produce confidence; tests that enumerate internal calls produce noise."
- Says: "Jest's own documentation mocks an HTTP client for this reason, so that the test does not hit the real API." "Testing Library's guiding principle is that tests that resemble the way the software is used give more confidence." "Neither source says that own code must not be mocked: that part is this library's own reading of them."

**Directive of option 1**

- Said: "jest.mock() or jest.fn() is used to replace modules and functions that represent an external boundary the test cannot own: network clients (axios, fetch, node:http), database drivers (Prisma client, pg, knex), file system operations (node:fs when I/O is not the SUT), message queues and time (jest.useFakeTimers for Date / setTimeout)."
- Says: "jest.mock() or jest.fn() (vi.mock() or vi.fn() in Vitest) is used to replace modules and functions that represent an external boundary the test cannot own: network clients (axios, fetch, node:http), database drivers (Prisma client, pg, knex), file system operations (node:fs when I/O is not the SUT), message queues and time (jest.useFakeTimers for Date / setTimeout)."

### STYLE-NEEDLESS-COMPLEXITY-1

**Why**

- Said: nothing on this.
- Says: "ESLint documents the first shape." "The second is this library's own recommendation: the TypeScript handbook explains optional properties and does not judge them."

### JAVASCRIPT-REDUX-TOOLKIT-DEFAULT-1

**Directive of option 1**

- Said: "New Redux state is written with Redux Toolkit: createSlice for reducers and their action creators, configureStore for the store and createAsyncThunk (or RTK Query) for async flows."
- Says: "New Redux state is written with Redux Toolkit: createSlice for reducers and their action creators, configureStore for the store, RTK Query for data fetching and createAsyncThunk for other async flows."

**Remediation of option 1**

- Said: "Move async flows to createAsyncThunk or RTK Query."
- Says: "Move data fetching to RTK Query and other async flows to createAsyncThunk."

### JAVASCRIPT-NEST-DTOS-VALIDATION-PIPE-1

**Sources**

- Said: "NestJS Docs: Validation techniques: DTOs with class-validator <https://docs.nestjs.com/techniques/validation>"
- Says: "NestJS Docs: Validation techniques: DTOs with class-validator <https://docs.nestjs.com/application/validation>"

### JAVASCRIPT-ANGULAR-REACTIVE-FORMS-1

**Why**

- Said: nothing on this.
- Says: "Angular 21 added a third API, Signal Forms, which works best in new applications built with signals." "This rule compares the two older ones, and a project on Signal Forms follows neither option."

**Sources**

- Said: nothing on this.
- Says: "Angular: Signal Forms (Angular 21 and later) <https://angular.dev/guide/forms/signals/overview>"

### JAVASCRIPT-ANGULAR-SMART-PRESENTATIONAL-PATTERN-1

**Why**

- Said: "A presentational (dumb) component receives data via @Input() properties, emits user actions via @Output() events, and knows nothing about services, state management or business rules." "The pattern is: a route or top-level feature component is 'smart' (fetches data, subscribes to services, manages local state); its children are presentational (receive data as @Input, emit actions as @Output)."
- Says: "A presentational (dumb) component receives data via inputs (input() or @Input()), emits user actions via outputs (output() or @Output()), and knows nothing about services, state management or business rules." "The pattern is: a route or top-level feature component is 'smart' (fetches data, subscribes to services, manages local state); its children are presentational (receive data as inputs, emit actions as outputs)." "The Angular style guide asks for components that focus on presentation; the split in two kinds is this library's own recommendation."

**Directive of option 1**

- Said: "Components are classified as either smart/container (orchestrates state and data fetching via services, manages local state, handles business logic) or presentational/dumb (receives data via @Input(), emits actions via @Output(), owns no business logic or service dependencies)." "Presentational components accept data as @Input() and actions as @Output() EventEmitter; they do not inject services or manage global state."
- Says: "Components are classified as either smart/container (orchestrates state and data fetching via services, manages local state, handles business logic) or presentational/dumb (receives data via input() or @Input(), emits actions via output() or @Output(), owns no business logic or service dependencies)." "Presentational components do not inject services or manage global state."

**Remediation of option 1**

- Said: "Split the component that currently mixes data-fetching/business logic with presentation into a smart (container) component that owns the service calls and state, and a presentational component that receives data via @Input() and emits actions via @Output()."
- Says: "Split the component that currently mixes data-fetching/business logic with presentation into a smart (container) component that owns the service calls and state, and a presentational component that receives data via input() or @Input() and emits actions via output() or @Output()."
