# Addresses that could not be reached, Q1 2027

From the link check of 2026-12-22, run in a cloud session whose network allows a fixed list of hosts:
345 of 705 cited web addresses on 109 hosts gave no answer. **None of them is called dead.** A dead
link is one whose own server says that the page is gone. Nothing is known about these.

A sweep session has its own network settings, so its list can differ. Sweep 1 keeps its list in
`unreachable-sweep-1.md`.

## Hosts that matter most for the source list

These hold standards from the fixed list in `docs/CORPUS_REVIEW.md`. Some are not in the corpus as
written: the cited page redirects to them.

| Host | What it holds |
|---|---|
| top10.owasp.org | OWASP Top Ten 2025 and 2021 (owasp.org redirects there) |
| asvs.owasp.org | OWASP ASVS (owasp.org redirects there) |
| api-security.owasp.org | the risk pages of the OWASP API Security Top 10 |
| slsa.dev | SLSA |
| www.cisecurity.org | CIS Benchmarks |
| www.cisa.gov | CISA KEV |
| nvd.nist.gov and csrc.nist.gov | the NVD and the NIST publication pages |
| www.rfc-editor.org and datatracker.ietf.org | RFCs and drafts |
| docs.npmjs.com | npm, for candidate 13 (not cited by a rule) |

## Rules that sweep 1 can finish now (33)

Every page that sweep 1 could not open for these rules answered in the link check, so a session with
the same settings as this one can read them:

ARCH-MIDDLEWARE-FIRST-1 (UNCERTAIN), ARCH-NO-LEAKY-ERROR-DETAILS-1 (UNCERTAIN), ARCH-NO-STORE-SENSITIVE-RESPONSES-1 (UNCERTAIN), ARCH-OBSERVABILITY-LOG-CONSISTENCY-1 (CURRENT), ARCH-OBSERVABILITY-SILENT-FAILURE-1 (CURRENT), ARCH-RESPONSE-FIELD-PROJECTION-1 (CURRENT), CICD-PRIVILEGED-DEPLOY-GATE-1 (UNCERTAIN), CICD-SECRETS-VIA-SECRETS-STORE-1 (SHIFTED), SEC-CSRF-SERVER-RENDERED-FORMS-1 (UNCERTAIN), SEC-NO-COMMAND-INJECTION-1 (CURRENT), SEC-NO-DISABLED-TLS-1 (CURRENT), SEC-NO-HARDCODED-SECRETS-1 (CURRENT), SEC-NO-OPEN-REDIRECT-1 (CURRENT), SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1 (CURRENT), SEC-NO-RAW-SQL-CONCAT-1 (UNCERTAIN), SEC-NO-SECRET-FILE-1 (UNCERTAIN), SEC-NO-SENSITIVE-DATA-IN-LOGS-1 (CURRENT), SEC-NO-VENDOR-TOKEN-1 (UNCERTAIN), SEC-NO-WEAK-TOKEN-RANDOMNESS-1 (UNCERTAIN), SPIRIT-FILE-SIZE-1 (CURRENT), SQL-AUDIT-COLUMNS-1 (UNCERTAIN), SQL-DB-INDEX-1 (UNCERTAIN), SQL-DB-INDEX-2 (SHIFTED), SQL-ENUM-TEXT-CONSTRAINT-1 (CURRENT), SQL-FK-CASCADE-FINANCIAL-1 (SHIFTED), SQL-INVARIANTS-CONSTRAINTS-1 (CURRENT), SQL-MONEY-FLOAT-1 (CURRENT), SQL-PRIVILEGED-WRITE-AUDIT-1 (UNCERTAIN), SQL-SOFT-DELETE-PARTIAL-INDEX-1 (UNCERTAIN), SQL-TIMESTAMPTZ-1 (CURRENT), UI-AUTH-TOKEN-STORAGE-1 (UNCERTAIN), UI-SHARED-PRIMITIVE-1 (UNCERTAIN), UI-STATE-SHAPE-1 (SHIFTED).

## Hosts to allow, most addresses first

```
 32  github.com
 27  docs.rs
 21  martinfowler.com
 17  doc.rust-lang.org
 15  go.dev
 13  docs.aws.amazon.com
 12  guides.rubyonrails.org
  9  dioxuslabs.com
  7  docs.spring.io
  7  docs.stripe.com
  7  owasp.org
  7  www.sea-ql.org
  6  pmd.github.io
  6  rust-lang.github.io
  6  testing.googleblog.com
  6  xunitpatterns.com
  5  gorm.io
  4  brakemanscanner.org
  4  developer.hashicorp.com
  4  rules.sonarsource.com
  4  semgrep.dev
  4  spotbugs.readthedocs.io
  4  tokio.rs
  4  www.rfc-editor.org
  4  www.rubydoc.info
  3  api.rubyonrails.org
  3  checkstyle.org
  3  datatracker.ietf.org
  3  find-sec-bugs.github.io
  3  google.github.io
  3  grpc.io
  3  maven.apache.org
  2  docs.junit.org
  2  docs.rubocop.org
  2  gin-gonic.com
  2  jinja.palletsprojects.com
  2  nexte.st
  2  pugjs.org
  2  rspec.info
  2  rubystyle.guide
  2  securitylab.github.com
  2  tanstack.com
  2  www.fastruby.io
  2  www.oreilly.com
  1  arxiv.org
  1  assertj.github.io
  1  atomicdesign.bradfrost.com
  1  blog.cleancoder.com
  1  cbea.ms
  1  cloud.google.com
  1  codeql.github.com
  1  commitlint.js.org
  1  continuousdelivery.com
  1  csrc.nist.gov
  1  deepmind.google
  1  devblogs.microsoft.com
  1  developer.paypal.com
  1  developers.google.com
  1  diataxis.fr
  1  docs.anthropic.com
  1  docs.oracle.com
  1  docs.ruby-lang.org
  1  docs.sqlfluff.com
  1  dora.dev
  1  endoflife.date
  1  errorprone.info
  1  evilmartians.com
  1  git-scm.com
  1  github.blog
  1  go-proverbs.github.io
  1  golangci-lint.run
  1  google.aip.dev
  1  grafana.com
  1  guide.elm-lang.org
  1  handlebarsjs.com
  1  javadoc.io
  1  lexi-lambda.github.io
  1  llvm.org
  1  mozilla.github.io
  1  nvd.nist.gov
  1  nvie.com
  1  osv.dev
  1  postgrest.org
  1  research.google
  1  rspec.rubystyle.guide
  1  s2.q4cdn.com
  1  securego.io
  1  site.mockito.org
  1  slsa.dev
  1  sre.google
  1  trunkbaseddevelopment.com
  1  web.dev
  1  www.amazon.com
  1  www.betterspecs.org
  1  www.cisa.gov
  1  www.cisecurity.org
  1  www.codewithjason.com
  1  www.cognitect.com
  1  www.conventionalcommits.org
  1  www.edpb.europa.eu
  1  www.gobeyond.dev
  1  www.manning.com
  1  www.mountaingoatsoftware.com
  1  www.pcisecuritystandards.org
  1  www.prisma.io
  1  www.smashingmagazine.com
  1  www.w3.org
  1  www.wiley.com
  1  xunit.net
```

## Every address

### api.rubyonrails.org

- https://api.rubyonrails.org/classes/ActionView/Helpers/OutputSafetyHelper.html (SEC-NO-UNSAFE-HTML-SINK-1)
- https://api.rubyonrails.org/classes/ActiveSupport/Concern.html (RUBY-CONCERNS-JUDICIOUSLY-1)
- https://api.rubyonrails.org/classes/String.html (SEC-NO-UNSAFE-HTML-SINK-1)

### arxiv.org

- https://arxiv.org/abs/2404.13076 (ORCH-REVIEWER-SPLIT-1)

### assertj.github.io

- https://assertj.github.io/doc/ (JAVA-TESTING-ASSERTIONS-ASSERTJ-1)

### atomicdesign.bradfrost.com

- https://atomicdesign.bradfrost.com/chapter-2/ (RUST-DIOXUS-14)

### blog.cleancoder.com

- https://blog.cleancoder.com/uncle-bob/2012/08/13/the-clean-architecture.html (ARCH-NO-CROSS-BOUNDARY-IMPORTS-1)

### brakemanscanner.org

- https://brakemanscanner.org/docs/warning_types/dangerous_eval/ (RUBY-AVOID-EVAL-SEND-1)
- https://brakemanscanner.org/docs/warning_types/dangerous_send/ (RUBY-AVOID-EVAL-SEND-1)
- https://brakemanscanner.org/docs/warning_types/mass_assignment/ (RUBY-RAILS-STRONG-PARAMS-1)
- https://brakemanscanner.org/docs/warning_types/sql_injection/ (RUBY-RAILS-NO-STRING-SQL-1)

### cbea.ms

- https://cbea.ms/git-commit/ (PROCESS-COMMIT-DOC-1)

### checkstyle.org

- https://checkstyle.org/checks/blocks/emptycatchblock.html (JAVA-EXCEPTION-HANDLING-1)
- https://checkstyle.org/checks/design/finalclass.html (JAVA-IMMUTABILITY-FINAL-1)
- https://checkstyle.org/checks/design/visibilitymodifier.html (JAVA-IMMUTABILITY-FINAL-1)

### cloud.google.com

- https://cloud.google.com/storage/docs/public-access-prevention (IAC-TERRAFORM-PUBLIC-BUCKET-1)

### codeql.github.com

- https://codeql.github.com/ (CICD-CODEQL-SECURITY-SCAN-1)

### commitlint.js.org

- https://commitlint.js.org/ (PROCESS-ADO-LINK-1, PROCESS-COMMIT-DOC-1, PROCESS-CONVENTIONAL-COMMIT-1)

### continuousdelivery.com

- https://continuousdelivery.com/ (ORCH-ENV-GATED-QUALITY-1)

### csrc.nist.gov

- https://csrc.nist.gov/pubs/sp/800/53/r5/upd1/final (IAC-TERRAFORM-ENCRYPTION-AT-REST-1, IAC-TERRAFORM-WILDCARD-IAM-POLICY-1)

### datatracker.ietf.org

- https://datatracker.ietf.org/doc/draft-ietf-httpapi-idempotency-key-header/ (ARCH-IDEMPOTENCY-KEYS-1)
- https://datatracker.ietf.org/doc/html/draft-ietf-oauth-security-topics (ARCH-TOKEN-REFRESH-ROTATION-1)
- https://datatracker.ietf.org/doc/html/rfc6749#section-10.4 (ARCH-TOKEN-REFRESH-ROTATION-1)

### deepmind.google

- https://deepmind.google/discover/blog/specification-gaming-the-flip-side-of-ai-ingenuity/ (AGENTIC-NO-TEST-TAMPER-1)

### devblogs.microsoft.com

- https://devblogs.microsoft.com/devops/release-flow-how-we-do-branching-on-the-vsts-team/ (ARCH-TRIGGER-ENV-1)

### developer.hashicorp.com

- https://developer.hashicorp.com/terraform/language/backend/s3 (IAC-TERRAFORM-REMOTE-STATE-1)
- https://developer.hashicorp.com/terraform/language/manage-sensitive-data (IAC-TERRAFORM-REMOTE-STATE-1)
- https://developer.hashicorp.com/terraform/language/meta-arguments/lifecycle (IAC-TERRAFORM-DELETION-PROTECTION-1)
- https://developer.hashicorp.com/terraform/language/state/locking (IAC-TERRAFORM-REMOTE-STATE-1)

### developer.paypal.com

- https://developer.paypal.com/api/rest/webhooks/rest/ (ARCH-WEBHOOK-EVENT-DEDUP-1)

### developers.google.com

- https://developers.google.com/machine-learning/crash-course/classification/accuracy-precision-recall (ORCH-PRECISION-RECALL-1)

### diataxis.fr

- https://diataxis.fr/ (PROC-STORY-DOCS-1)

### dioxuslabs.com

- https://dioxuslabs.com/learn/0.6/essentials/async/ (RUST-DIOXUS-6)
- https://dioxuslabs.com/learn/0.6/essentials/state/ (RUST-DIOXUS-3)
- https://dioxuslabs.com/learn/0.6/guides/fullstack/ (RUST-DIOXUS-11)
- https://dioxuslabs.com/learn/0.6/guides/fullstack/server_functions (RUST-DIOXUS-9)
- https://dioxuslabs.com/learn/0.6/reference/components (RUST-DIOXUS-2)
- https://dioxuslabs.com/learn/0.6/reference/context (RUST-DIOXUS-4)
- https://dioxuslabs.com/learn/0.6/reference/event_handlers (RUST-DIOXUS-7)
- https://dioxuslabs.com/learn/0.6/reference/rsx (RUST-DIOXUS-8)
- https://dioxuslabs.com/learn/0.6/reference/use_resource (RUST-DIOXUS-6)

### doc.rust-lang.org

- https://doc.rust-lang.org/book/ch07-00-managing-growing-projects-with-packages-crates-and-modules.html (RUST-DOMAIN-1)
- https://doc.rust-lang.org/book/ch09-02-recoverable-errors-with-result.html (RUST-DOMAIN-4, RUST-DOMAIN-6)
- https://doc.rust-lang.org/book/ch09-03-to-panic-or-not-to-panic.html (RUST-NO-UNWRAP-1)
- https://doc.rust-lang.org/book/ch10-02-traits.html (RUST-TESTING-5)
- https://doc.rust-lang.org/book/ch11-01-writing-tests.html (RUST-TESTING-3, RUST-TESTING-4)
- https://doc.rust-lang.org/book/ch11-02-running-tests.html (RUST-TESTING-6)
- https://doc.rust-lang.org/book/ch11-03-test-organization.html (RUST-TESTING-1, RUST-TESTING-2)
- https://doc.rust-lang.org/book/ch14-02-publishing-to-crates-io.html#making-useful-documentation-comments (RUST-TESTING-7)
- https://doc.rust-lang.org/book/ch17-00-async-await.html (RUST-DOMAIN-5)
- https://doc.rust-lang.org/clippy/lint_configuration.html (RUST-NO-UNWRAP-1)
- https://doc.rust-lang.org/reference/attributes/testing.html (RUST-TESTING-1)
- https://doc.rust-lang.org/reference/items/modules.html (RUST-DOMAIN-1)
- https://doc.rust-lang.org/rust-by-example/generics/new_types.html (RUST-DOMAIN-2)
- https://doc.rust-lang.org/rust-by-example/testing/doc_testing.html (RUST-TESTING-7)
- https://doc.rust-lang.org/rust-by-example/testing/integration_testing.html (RUST-TESTING-2)
- https://doc.rust-lang.org/rust-by-example/testing/unit_testing.html (RUST-TESTING-1, RUST-TESTING-4)
- https://doc.rust-lang.org/rustdoc/write-documentation/documentation-tests.html (RUST-TESTING-7)

### docs.anthropic.com

- https://docs.anthropic.com/en/docs/about-claude/models/choosing-a-model (ORCH-MODEL-TIERING-1)

### docs.aws.amazon.com

- https://docs.aws.amazon.com/AmazonRDS/latest/UserGuide/Overview.Encryption.html (IAC-TERRAFORM-ENCRYPTION-AT-REST-1)
- https://docs.aws.amazon.com/AmazonRDS/latest/UserGuide/USER_DeleteInstance.html (IAC-TERRAFORM-DELETION-PROTECTION-1)
- https://docs.aws.amazon.com/AmazonRDS/latest/UserGuide/USER_VPC.WorkingWithRDSInstanceinaVPC.html (IAC-TERRAFORM-DATABASE-EXPOSURE-1)
- https://docs.aws.amazon.com/AmazonS3/latest/userguide/ServerLogs.html (IAC-TERRAFORM-ACCESS-LOGGING-1)
- https://docs.aws.amazon.com/AmazonS3/latest/userguide/access-control-block-public-access.html (IAC-TERRAFORM-PUBLIC-BUCKET-1)
- https://docs.aws.amazon.com/IAM/latest/UserGuide/best-practices.html (IAC-TERRAFORM-WILDCARD-IAM-POLICY-1)
- https://docs.aws.amazon.com/elasticloadbalancing/latest/application/load-balancer-access-logs.html (IAC-TERRAFORM-ACCESS-LOGGING-1)
- https://docs.aws.amazon.com/securityhub/latest/userguide/ec2-controls.html (IAC-TERRAFORM-ENCRYPTION-AT-REST-1, IAC-TERRAFORM-NETWORK-EXPOSURE-1)
- https://docs.aws.amazon.com/securityhub/latest/userguide/elb-controls.html (IAC-TERRAFORM-ACCESS-LOGGING-1)
- https://docs.aws.amazon.com/securityhub/latest/userguide/iam-controls.html (IAC-TERRAFORM-WILDCARD-IAM-POLICY-1)
- https://docs.aws.amazon.com/securityhub/latest/userguide/rds-controls.html (IAC-TERRAFORM-DATABASE-EXPOSURE-1, IAC-TERRAFORM-DELETION-PROTECTION-1, IAC-TERRAFORM-ENCRYPTION-AT-REST-1)
- https://docs.aws.amazon.com/securityhub/latest/userguide/s3-controls.html (IAC-TERRAFORM-ACCESS-LOGGING-1, IAC-TERRAFORM-PUBLIC-BUCKET-1)
- https://docs.aws.amazon.com/vpc/latest/userguide/security-group-rules.html (IAC-TERRAFORM-NETWORK-EXPOSURE-1)

### docs.junit.org

- https://docs.junit.org/5.14.1/writing-tests/annotations.html (JAVA-TESTING-AAA-STRUCTURE-1, JAVA-TESTING-DETERMINISTIC-1, JAVA-TESTING-INTEGRATION-TEST-LOCATION-1)
- https://docs.junit.org/6.0.2/writing-tests/display-names.html (JAVA-TESTING-NAMING-1)

### docs.oracle.com

- https://docs.oracle.com/en/java/javase/21/docs/api/java.base/java/util/Optional.html (JAVA-OPTIONAL-OVER-NULL-1)

### docs.rs

- https://docs.rs/axum/latest/axum/ (RUST-AXUM-HANDLERS-THIN-DELEGATE-1)
- https://docs.rs/axum/latest/axum/extract/index.html (RUST-AXUM-EXTRACTORS-VALIDATE-1)
- https://docs.rs/axum/latest/axum/extract/index.html#building-extractors-that-rely-on-other-extractors (RUST-AXUM-EXTRACTORS-VALIDATE-1)
- https://docs.rs/axum/latest/axum/extract/struct.DefaultBodyLimit.html (RUST-AXUM-TIMEOUT-LIMITS-1)
- https://docs.rs/axum/latest/axum/extract/struct.Path.html (ARCH-TYPED-PATH-PARAMS-1)
- https://docs.rs/axum/latest/axum/extract/struct.State.html (RUST-AXUM-STATE-SHARED-DEPS-1)
- https://docs.rs/axum/latest/axum/middleware/index.html (RUST-AXUM-MIDDLEWARE-TOWER-1)
- https://docs.rs/axum/latest/axum/response/index.html (RUST-AXUM-TYPED-ERROR-RESPONSE-1)
- https://docs.rs/axum/latest/axum/struct.Router.html (RUST-AXUM-STATE-SHARED-DEPS-1)
- https://docs.rs/dioxus/latest/dioxus/prelude/fn.use_effect.html (RUST-DIOXUS-5)
- https://docs.rs/mockall/latest/mockall/ (RUST-TESTING-5)
- https://docs.rs/sea-orm/latest/sea_orm/ (RUST-SEAORM-RAW-SQL-ESCAPE-1)
- https://docs.rs/sea-orm/latest/sea_orm/derive.DeriveActiveEnum.html (RUST-ENTITIES-12)
- https://docs.rs/sea-orm/latest/sea_orm/derive.DeriveEntityModel.html (RUST-ENTITIES-1, RUST-ENTITIES-13, RUST-ENTITIES-2)
- https://docs.rs/sqlx/latest/sqlx/macro.migrate.html (RUST-SQLX-MIGRATIONS-CHECKED-IN-1)
- https://docs.rs/sqlx/latest/sqlx/macro.query.html (RUST-SQLX-COMPILE-CHECKED-QUERIES-1)
- https://docs.rs/sqlx/latest/sqlx/pool/struct.Pool.html (RUST-SQLX-CONNECTION-POOL-SIZED-1)
- https://docs.rs/sqlx/latest/sqlx/pool/struct.PoolOptions.html (RUST-SQLX-CONNECTION-POOL-SIZED-1)
- https://docs.rs/sqlx/latest/sqlx/struct.Transaction.html (RUST-SQLX-TRANSACTIONS-MULTI-WRITE-1)
- https://docs.rs/thiserror/latest/thiserror/ (RUST-DOMAIN-4)
- https://docs.rs/tokio/latest/tokio/macro.select.html (RUST-TOKIO-CANCELLATION-SAFE-SELECTS-1)
- https://docs.rs/tokio/latest/tokio/process/struct.Command.html#method.kill_on_drop (ARCH-RESOURCE-LIFECYCLE-1)
- https://docs.rs/tokio/latest/tokio/sync/mpsc/index.html (RUST-TOKIO-BOUNDED-CHANNELS-1)
- https://docs.rs/tokio/latest/tokio/sync/struct.Mutex.html (RUST-TOKIO-NO-STD-MUTEX-ACROSS-AWAIT-1)
- https://docs.rs/tokio/latest/tokio/task/fn.spawn_blocking.html (RUST-TOKIO-NO-BLOCKING-IN-ASYNC-1)
- https://docs.rs/tokio/latest/tokio/task/struct.JoinSet.html (RUST-TOKIO-STRUCTURED-CONCURRENCY-JOINSET-1)
- https://docs.rs/tower-http/latest/tower_http/timeout/index.html (RUST-AXUM-TIMEOUT-LIMITS-1)

### docs.rubocop.org

- https://docs.rubocop.org/rubocop-rspec/latest/cops_rspec.html (RUBY-TESTING-AAA-STRUCTURE-1, RUBY-TESTING-DESCRIBE-NAMING-1, RUBY-TESTING-DETERMINISTIC-NO-FLAKY-1)
- https://docs.rubocop.org/rubocop/cops_metrics.html#metricsmethodlength (RUBY-SMALL-METHODS-1)

### docs.ruby-lang.org

- https://docs.ruby-lang.org/en/master/ERB.html (SEC-NO-UNSAFE-HTML-SINK-1)

### docs.spring.io

- https://docs.spring.io/spring-boot/reference/features/external-config.html#features.external-config.typesafe-configuration-properties (JAVA-SPRING-CONFIGURATION-PROPERTIES-1)
- https://docs.spring.io/spring-data/jpa/reference/jpa/query-methods.html#jpa.entity-graph (JAVA-SPRING-NO-NPLUS1-FETCH-JOIN-1)
- https://docs.spring.io/spring-framework/reference/core/beans/classpath-scanning.html (JAVA-SPRING-LAYERED-ARCHITECTURE-1, JAVA-SPRING-THIN-CONTROLLERS-1)
- https://docs.spring.io/spring-framework/reference/core/beans/dependencies/factory-collaborators.html (JAVA-SPRING-CONSTRUCTOR-INJECTION-1)
- https://docs.spring.io/spring-framework/reference/data-access/transaction/declarative/annotations.html (JAVA-SPRING-LAYERED-ARCHITECTURE-1, JAVA-SPRING-TRANSACTIONAL-SERVICE-LAYER-1)
- https://docs.spring.io/spring-framework/reference/web/webmvc/mvc-controller/ann-validation.html (JAVA-SPRING-DTO-BOUNDARY-1, JAVA-SPRING-VALID-REQUEST-VALIDATION-1)
- https://docs.spring.io/spring-security/reference/servlet/authorization/method-security.html (JAVA-SPRING-METHOD-SECURITY-1)

### docs.sqlfluff.com

- https://docs.sqlfluff.com/en/stable/reference/rules.html#sqlfluff.rules.sphinx.Rule_PG01 (PROC-CI-MIGRATION-HYGIENE-1)

### docs.stripe.com

- https://docs.stripe.com/api/idempotent_requests (ARCH-IDEMPOTENCY-KEYS-1)
- https://docs.stripe.com/api/versioning (ARCH-API-VERSIONING-1)
- https://docs.stripe.com/currencies#zero-decimal (ARCH-CURRENCY-CONSISTENCY-1)
- https://docs.stripe.com/payments/accept-a-payment?platform=web&ui=elements (ARCH-SERVER-COMPUTED-AMOUNT-1)
- https://docs.stripe.com/webhooks#best-practices (ARCH-PAYMENT-RECONCILIATION-1)
- https://docs.stripe.com/webhooks#handle-duplicate-events (ARCH-WEBHOOK-EVENT-DEDUP-1)
- https://docs.stripe.com/webhooks#verify-official-libraries (ARCH-WEBHOOK-SIGNATURE-VERIFICATION-1)

### dora.dev

- https://dora.dev/ (ORCH-ENV-GATED-QUALITY-1)

### endoflife.date

- https://endoflife.date/ (SEC-NO-END-OF-LIFE-RUNTIME-1)

### errorprone.info

- https://errorprone.info/bugpattern/StreamResourceLeak (JAVA-RESOURCE-MANAGEMENT-1)

### evilmartians.com

- https://evilmartians.com/chronicles/flaky-tests-be-gone-long-lasting-relief-chronic-ci-retry-irritation (RUBY-TESTING-DETERMINISTIC-NO-FLAKY-1)

### find-sec-bugs.github.io

- https://find-sec-bugs.github.io/bugs.htm#HARD_CODE_KEY (JAVA-NO-HARDCODED-SECRETS-1)
- https://find-sec-bugs.github.io/bugs.htm#HARD_CODE_PASSWORD (JAVA-NO-HARDCODED-SECRETS-1)
- https://find-sec-bugs.github.io/bugs.htm#SQL_INJECTION_JDBC (JAVA-SQL-PARAMETERIZED-1)

### gin-gonic.com

- https://gin-gonic.com/en/docs/binding/binding-and-validation/ (GO-WEB-REQUEST-BINDING-VALIDATION-1)
- https://gin-gonic.com/en/docs/middleware/using-middleware/ (GO-WEB-MIDDLEWARE-CROSS-CUTTING-1)

### git-scm.com

- https://git-scm.com/docs/gitworkflows (ARCH-TRUNK-SYNC-1)

### github.blog

- https://github.blog/engineering/architecture-optimization/delivering-octicons-with-svg/ (RUST-DIOXUS-12)

### github.com

- https://github.com/angular-eslint/angular-eslint/blob/main/packages/eslint-plugin-template/src/rules/no-call-expression.ts (JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1)
- https://github.com/angular-eslint/angular-eslint/blob/main/packages/eslint-plugin/README.md (JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1, JAVASCRIPT-ANGULAR-SUBSCRIPTION-CLEANUP-1)
- https://github.com/angular-eslint/angular-eslint/blob/main/packages/eslint-plugin/src/rules/prefer-inject.ts (JAVASCRIPT-ANGULAR-DI-CONSTRUCTOR-OR-INJECT-1)
- https://github.com/angular-eslint/angular-eslint/blob/main/packages/eslint-plugin/src/rules/prefer-standalone.ts (JAVASCRIPT-ANGULAR-STANDALONE-COMPONENTS-1)
- https://github.com/anthropics/anthropic-sdk-typescript (AI-APP-NO-BROWSER-PROVIDER-CALLS-1)
- https://github.com/devlooped/moq (CSHARP-TESTING-MOCK-AT-BOUNDARY-1)
- https://github.com/firebase/firebase-tools/blob/master/templates/init/firestore/firestore.rules (FIREBASE-RULES-TEST-MODE-1)
- https://github.com/firebase/functions-samples/blob/main/Node-1st-gen/authorized-https-endpoint/functions/index.js (FIREBASE-FUNCTIONS-AUTH-1)
- https://github.com/flyerhzm/bullet (RUBY-RAILS-EAGER-LOAD-1)
- https://github.com/github/codeql-cli-binaries/blob/main/LICENSE.md (CICD-CODEQL-SECURITY-SCAN-1)
- https://github.com/gitleaks/gitleaks (RUBY-RAILS-NO-SECRETS-IN-CODE-1)
- https://github.com/go-playground/validator (GO-WEB-REQUEST-BINDING-VALIDATION-1)
- https://github.com/google-gemini/deprecated-generative-ai-js/blob/main/src/gen-ai.ts (AI-APP-NO-BROWSER-PROVIDER-CALLS-1)
- https://github.com/google/osv-scanner (CICD-DEPENDENCY-AUDIT-1)
- https://github.com/googleapis/js-genai (AI-APP-NO-BROWSER-PROVIDER-CALLS-1)
- https://github.com/handlebars-lang/handlebars.js/blob/master/spec/basic.js (SEC-NO-UNSAFE-HTML-SINK-1)
- https://github.com/jest-community/eslint-plugin-jest/blob/main/README.md (JAVASCRIPT-TESTING-DETERMINISTIC-1, JAVASCRIPT-TESTING-MOCK-AT-BOUNDARIES-1, JAVASCRIPT-TESTING-NAMING-1, JAVASCRIPT-TESTING-NO-DISABLED-TESTS-1)
- https://github.com/jest-community/eslint-plugin-jest/blob/main/docs/rules/expect-expect.md (TESTING-MEANINGFUL-ASSERTION-1)
- https://github.com/jest-community/eslint-plugin-jest/blob/main/docs/rules/no-conditional-expect.md (JAVASCRIPT-TESTING-AAA-STRUCTURE-1, JAVASCRIPT-TESTING-DETERMINISTIC-1)
- https://github.com/jest-community/eslint-plugin-jest/blob/main/docs/rules/no-disabled-tests.md (JAVASCRIPT-TESTING-NO-DISABLED-TESTS-1)
- https://github.com/jest-community/eslint-plugin-jest/blob/main/docs/rules/no-identical-title.md (JAVASCRIPT-TESTING-NAMING-1)
- https://github.com/jsx-eslint/eslint-plugin-react/blob/master/docs/rules/no-array-index-key.md (JAVASCRIPT-REACT-KEYED-LISTS-1)
- https://github.com/launchbadge/sqlx/blob/main/README.md (RUST-SQLX-COMPILE-CHECKED-QUERIES-1)
- https://github.com/mde/ejs/blob/main/README.md (SEC-NO-UNSAFE-HTML-SINK-1)
- https://github.com/microsoft/api-guidelines/blob/master/Guidelines.md (ARCH-API-VERSIONING-1)
- https://github.com/openai/openai-node (AI-APP-NO-BROWSER-PROVIDER-CALLS-1)
- https://github.com/ossf/scorecard/blob/main/docs/checks.md#token-permissions (CICD-LEAST-PRIVILEGE-TOKEN-1)
- https://github.com/rspec/rspec-mocks (RUBY-TESTING-MOCK-AT-BOUNDARY-1)
- https://github.com/rubocop/rubocop/blob/master/lib/rubocop/cop/style/frozen_string_literal_comment.rb (RUBY-FROZEN-STRING-LITERAL-1)
- https://github.com/thoughtbot/factory_bot (RUBY-TESTING-FACTORIES-OVER-FIXTURES-1)
- https://github.com/thoughtbot/factory_bot/blob/main/GETTING_STARTED.md (RUBY-TESTING-FACTORIES-OVER-FIXTURES-1)
- https://github.com/zizmorcore/zizmor (CICD-PIN-THIRD-PARTY-ACTIONS-1)

### go-proverbs.github.io

- https://go-proverbs.github.io/ (GO-SMALL-INTERFACES-1)

### go.dev

- https://go.dev/blog/go1.13-errors (GO-ERROR-WRAPPING-WITH-FMT-W-1)
- https://go.dev/blog/slog (GO-LOGGING-STRUCTURED-1)
- https://go.dev/doc/articles/race_detector (GO-NO-GOROUTINE-GLOBALS-1, PROC-PR-CONCURRENCY-1)
- https://go.dev/doc/code#Testing (GO-TESTING-COLOCATED-TEST-FILES-1)
- https://go.dev/doc/effective_go#defer (GO-GOROUTINE-LEAKS-DEFER-CLEANUP-1)
- https://go.dev/doc/effective_go#goroutines (GO-NO-GOROUTINE-GLOBALS-1)
- https://go.dev/doc/effective_go#interfaces_and_types (GO-ACCEPT-INTERFACES-RETURN-STRUCTS-1, GO-SMALL-INTERFACES-1, GO-TESTING-MOCK-AT-INTERFACE-BOUNDARY-1)
- https://go.dev/doc/effective_go#names (GO-PACKAGE-BOUNDARIES-CLEAR-1)
- https://go.dev/doc/go1.4#internalpackages (GO-PACKAGE-BOUNDARIES-CLEAR-1)
- https://go.dev/wiki/CodeReviewComments#contexts (GO-CONTEXT-PROPAGATION-1, GO-GORM-CONTEXT-QUERIES-1, GO-GRPC-CONTEXT-DEADLINES-1, GO-WEB-HANDLER-TIMEOUTS-1)
- https://go.dev/wiki/CodeReviewComments#goroutine-lifetimes (GO-GOROUTINE-LEAKS-DEFER-CLEANUP-1, GO-GRPC-STREAMING-CLEANUP-1)
- https://go.dev/wiki/CodeReviewComments#handle-errors (GO-ERRORS-MUST-BE-CHECKED-1)
- https://go.dev/wiki/CodeReviewComments#interfaces (GO-ACCEPT-INTERFACES-RETURN-STRUCTS-1, GO-TESTING-MOCK-AT-INTERFACE-BOUNDARY-1)
- https://go.dev/wiki/TableDrivenTests (GO-TESTING-TABLE-DRIVEN-T-RUN-1)
- https://go.dev/wiki/TestComments (GO-TESTING-HELPER-T-HELPER-1, GO-TESTING-TABLE-DRIVEN-T-RUN-1)

### golangci-lint.run

- https://golangci-lint.run/docs/linters/ (GO-CONTEXT-PROPAGATION-1, GO-ERRORS-MUST-BE-CHECKED-1, GO-TESTING-BLACK-BOX-PKG-TEST-1, GO-TESTING-DETERMINISTIC-NO-TIME-SLEEP-1, GO-TESTING-HELPER-T-HELPER-1)

### google.aip.dev

- https://google.aip.dev/158 (ARCH-CURSOR-PAGINATION-1)

### google.github.io

- https://google.github.io/osv-scanner/ (CICD-DEPENDENCY-AUDIT-1)
- https://google.github.io/osv-scanner/usage/ (CICD-DEPENDENCY-AUDIT-1)
- https://google.github.io/styleguide/javaguide.html#s6.2-caught-exceptions (JAVA-EXCEPTION-HANDLING-1)

### gorm.io

- https://gorm.io/docs/context.html (GO-GORM-CONTEXT-QUERIES-1)
- https://gorm.io/docs/migration.html (GO-GORM-MIGRATIONS-MANAGED-1)
- https://gorm.io/docs/preload.html (GO-GORM-NO-N-PLUS-ONE-1)
- https://gorm.io/docs/sql_builder.html (GO-GORM-PARAMETERIZED-QUERIES-1)
- https://gorm.io/docs/transactions.html (GO-GORM-TRANSACTIONS-MULTI-WRITE-1)

### grafana.com

- https://grafana.com/blog/2024/02/09/how-i-write-http-services-in-go-after-13-years/ (GO-HANDLER-SERVICE-REPOSITORY-1)

### grpc.io

- https://grpc.io/docs/guides/deadlines/ (GO-GRPC-CONTEXT-DEADLINES-1)
- https://grpc.io/docs/guides/status-codes/ (GO-GRPC-STATUS-CODES-CORRECT-1)
- https://grpc.io/docs/languages/go/basics/ (GO-GRPC-PROTO-GENERATED-IMMUTABLE-1, GO-GRPC-STREAMING-CLEANUP-1)

### guide.elm-lang.org

- https://guide.elm-lang.org/architecture/ (RUST-PURE-STATE-TRANSITIONS-1)

### guides.rubyonrails.org

- https://guides.rubyonrails.org/action_controller_overview.html (RUBY-RAILS-SKINNY-CONTROLLERS-1)
- https://guides.rubyonrails.org/action_controller_overview.html#strong-parameters (RUBY-RAILS-MODEL-VALIDATIONS-1, RUBY-RAILS-STRONG-PARAMS-1)
- https://guides.rubyonrails.org/active_job_basics.html (RUBY-RAILS-BACKGROUND-JOBS-1)
- https://guides.rubyonrails.org/active_record_querying.html#eager-loading-associations (RUBY-RAILS-EAGER-LOAD-1, SQL-DB-NPLUSONE-1)
- https://guides.rubyonrails.org/active_record_querying.html#scopes (RUBY-RAILS-SCOPES-1)
- https://guides.rubyonrails.org/active_record_validations.html (RUBY-RAILS-MODEL-VALIDATIONS-1)
- https://guides.rubyonrails.org/active_support_core_extensions.html (SEC-NO-UNSAFE-HTML-SINK-1)
- https://guides.rubyonrails.org/engines.html#concerns (RUBY-CONCERNS-JUDICIOUSLY-1)
- https://guides.rubyonrails.org/security.html#cross-site-request-forgery-csrf (RUBY-RAILS-CSRF-1)
- https://guides.rubyonrails.org/security.html#custom-credentials (RUBY-RAILS-NO-SECRETS-IN-CODE-1)
- https://guides.rubyonrails.org/security.html#sql-injection (RUBY-RAILS-NO-STRING-SQL-1)
- https://guides.rubyonrails.org/testing.html (RUBY-TESTING-INTEGRATION-LOCATION-1, RUBY-TESTING-UNIT-FILE-LOCATION-1)

### handlebarsjs.com

- https://handlebarsjs.com/guide/expressions.html (SEC-NO-UNSAFE-HTML-SINK-1)

### javadoc.io

- https://javadoc.io/doc/org.mockito/mockito-core/latest/org/mockito/Mockito.html (JAVA-TESTING-MOCK-BOUNDARIES-1)

### jinja.palletsprojects.com

- https://jinja.palletsprojects.com/en/stable/api/ (SEC-NO-UNSAFE-HTML-SINK-1)
- https://jinja.palletsprojects.com/en/stable/templates/ (SEC-NO-UNSAFE-HTML-SINK-1)

### lexi-lambda.github.io

- https://lexi-lambda.github.io/blog/2019/11/05/parse-don-t-validate/ (ARCH-BOUNDARY-VALIDATION-1, ARCH-FETCH-THEN-AUTHORIZE-1, RUST-DIOXUS-13)

### llvm.org

- https://llvm.org/docs/DeveloperPolicy.html (PROC-REGRESSION-TEST-1)

### martinfowler.com

- https://martinfowler.com/articles/consumerDrivenContracts.html (INTEGRATION-API-CONTRACT-1)
- https://martinfowler.com/articles/evodb.html (ARCH-EXPAND-CONTRACT-1)
- https://martinfowler.com/articles/feature-toggles.html (PROC-FEATURE-FLAGS-1)
- https://martinfowler.com/articles/injection.html (ARCH-SERVICE-DI-1)
- https://martinfowler.com/articles/nonDeterminism.html (JAVA-TESTING-DETERMINISTIC-1)
- https://martinfowler.com/articles/practical-test-pyramid.html (TESTING-PYRAMID-1)
- https://martinfowler.com/articles/practical-test-pyramid.html#TheImportanceOfDecoupling (TESTING-BEHAVIOR-NOT-IMPLEMENTATION-1)
- https://martinfowler.com/articles/practical-test-pyramid.html#WriteTests (TESTING-DETERMINISTIC-1, TESTING-FAST-UNIT-TESTS-1, TESTING-ONE-ASSERTION-PER-TEST-1)
- https://martinfowler.com/bliki/GivenWhenThen.html (TESTING-ARRANGE-ACT-ASSERT-1, TESTING-AS-DOCUMENTATION-1)
- https://martinfowler.com/bliki/LocalDTO.html (ARCH-API-DTOS-1)
- https://martinfowler.com/bliki/MonolithFirst.html (ARCH-MONOLITH-FIRST-1)
- https://martinfowler.com/bliki/ParallelChange.html (ARCH-EXPAND-CONTRACT-1)
- https://martinfowler.com/bliki/TestPyramid.html (TESTING-PYRAMID-1)
- https://martinfowler.com/eaaCatalog/ (ARCH-STRICT-LAYERING-1)
- https://martinfowler.com/eaaCatalog/dataMapper.html (RUST-MAPPER-1)
- https://martinfowler.com/eaaCatalog/dataTransferObject.html (ARCH-API-DTOS-1)
- https://martinfowler.com/eaaCatalog/money.html (ARCH-EXACT-DECIMALS-1)
- https://martinfowler.com/eaaCatalog/repository.html (ARCH-REPO-PER-AGGREGATE-1, ARCH-REPO-RETURNS-DOMAIN-1, GO-HANDLER-SERVICE-REPOSITORY-1)
- https://martinfowler.com/eaaCatalog/serviceLayer.html (ARCH-HANDLER-NO-DB-1)
- https://martinfowler.com/eaaCatalog/unitOfWork.html (ARCH-EXPLICIT-TX-1, RUST-DOMAIN-7)
- https://martinfowler.com/eaaDev/PresentationModel.html (RUST-HEADLESS-CORE-1)

### maven.apache.org

- https://maven.apache.org/guides/introduction/introduction-to-the-standard-directory-layout.html (JAVA-TESTING-UNIT-TEST-LOCATION-1)
- https://maven.apache.org/surefire/maven-failsafe-plugin/examples/inclusion-exclusion.html (JAVA-TESTING-INTEGRATION-TEST-LOCATION-1)
- https://maven.apache.org/surefire/maven-surefire-plugin/examples/inclusion-exclusion.html (JAVA-TESTING-UNIT-TEST-LOCATION-1)

### mozilla.github.io

- https://mozilla.github.io/nunjucks/templating.html (SEC-NO-UNSAFE-HTML-SINK-1)

### nexte.st

- https://nexte.st/book/how-it-works.html (RUST-TESTING-6)
- https://nexte.st/book/retries.html (RUST-TESTING-6)

### nvd.nist.gov

- https://nvd.nist.gov/developers/vulnerabilities (SEC-NO-KNOWN-VULNERABLE-RUNTIME-1)

### nvie.com

- https://nvie.com/posts/a-successful-git-branching-model/ (PROCESS-BRANCH-NAMING-1)

### osv.dev

- https://osv.dev/ (CICD-DEPENDENCY-AUDIT-1)

### owasp.org

- https://owasp.org/API-Security/editions/2023/en/0xa1-broken-object-level-authorization/ (ARCH-REFUND-AUTHORIZATION-1)
- https://owasp.org/API-Security/editions/2023/en/0xa4-unrestricted-resource-consumption/ (ARCH-BOUNDED-LIST-READS-1)
- https://owasp.org/Top10/2021/A01_2021-Broken_Access_Control/index.html (SUPABASE-REALTIME-AUTHORIZATION-1, SUPABASE-RLS-ENABLED-1, SUPABASE-RLS-PERMISSIVE-TRUE-1, SUPABASE-STORAGE-DOWNLOAD-OWNERSHIP-1, SUPABASE-STORAGE-OBJECT-POLICY-1)
- https://owasp.org/Top10/A01_2021-Broken_Access_Control/ (INTEGRATION-AUTH-SEAM-1)
- https://owasp.org/Top10/A06_2021-Vulnerable_and_Outdated_Components/ (SEC-NO-END-OF-LIFE-RUNTIME-1, SEC-NO-KNOWN-VULNERABLE-RUNTIME-1)
- https://owasp.org/www-community/vulnerabilities/Deserialization_of_untrusted_data (SEC-NO-UNSAFE-DESERIALIZATION-1)
- https://owasp.org/www-project-application-security-verification-standard/ (ARCH-SERVER-AUTHZ-1, SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1)

### pmd.github.io

- https://pmd.github.io/pmd/pmd_rules_java_bestpractices.html#systemprintln (JAVA-LOGGING-STRUCTURED-1)
- https://pmd.github.io/pmd/pmd_rules_java_bestpractices.html#unittestcontainstoomanyasserts (JAVA-TESTING-AAA-STRUCTURE-1)
- https://pmd.github.io/pmd/pmd_rules_java_bestpractices.html#unittestshouldincludeassert (JAVA-TESTING-AAA-STRUCTURE-1, JAVA-TESTING-ASSERTIONS-ASSERTJ-1)
- https://pmd.github.io/pmd/pmd_rules_java_bestpractices.html#unittestshouldusetestannotation (JAVA-TESTING-NAMING-1)
- https://pmd.github.io/pmd/pmd_rules_java_design.html#excessivepubliccount (JAVA-SMALL-INTERFACES-1)
- https://pmd.github.io/pmd/pmd_rules_java_design.html#loosepackagecoupling (JAVA-PACKAGE-BY-FEATURE-1)

### postgrest.org

- https://postgrest.org/en/stable/references/api/tables_views.html#operators (SEC-NO-QUERY-GRAMMAR-INJECTION-1)

### pugjs.org

- https://pugjs.org/language/code.html (SEC-NO-UNSAFE-HTML-SINK-1)
- https://pugjs.org/language/interpolation.html (SEC-NO-UNSAFE-HTML-SINK-1)

### research.google

- https://research.google/pubs/modern-code-review-a-case-study-at-google/ (ORCH-PREREVIEW-1)

### rspec.info

- https://rspec.info/features/3-12/rspec-mocks/verifying-doubles/ (RUBY-TESTING-MOCK-AT-BOUNDARY-1)
- https://rspec.info/features/6-0/rspec-rails/directory-structure/ (RUBY-TESTING-INTEGRATION-LOCATION-1, RUBY-TESTING-UNIT-FILE-LOCATION-1)

### rspec.rubystyle.guide

- https://rspec.rubystyle.guide/ (RUBY-TESTING-AAA-STRUCTURE-1, RUBY-TESTING-DESCRIBE-NAMING-1)

### rubystyle.guide

- https://rubystyle.guide/#magic-comments (RUBY-FROZEN-STRING-LITERAL-1)
- https://rubystyle.guide/#short-methods (RUBY-SMALL-METHODS-1)

### rules.sonarsource.com

- https://rules.sonarsource.com/csharp/RSPEC-2068/ (CSHARP-NO-HARDCODED-SECRETS-1)
- https://rules.sonarsource.com/csharp/RSPEC-2486/ (CSHARP-NO-SWALLOWED-EXCEPTIONS-1)
- https://rules.sonarsource.com/csharp/rspec-2068/ (CSHARP-NO-HARDCODED-SECRETS-1)
- https://rules.sonarsource.com/java/RSPEC-2699/ (TESTING-MEANINGFUL-ASSERTION-1)

### rust-lang.github.io

- https://rust-lang.github.io/api-guidelines/dependability.html (RUST-DOMAIN-3)
- https://rust-lang.github.io/api-guidelines/interoperability.html (RUST-DOMAIN-4, RUST-DOMAIN-6)
- https://rust-lang.github.io/api-guidelines/naming.html (RUST-TESTING-3)
- https://rust-lang.github.io/api-guidelines/type-safety.html (RUST-DIOXUS-13, RUST-DOMAIN-2, RUST-DOMAIN-3)
- https://rust-lang.github.io/rust-clippy/master/index.html#tests_outside_test_module (RUST-TESTING-3)
- https://rust-lang.github.io/rust-clippy/master/index.html#unwrap_used (RUST-NO-UNWRAP-1)

### s2.q4cdn.com

- https://s2.q4cdn.com/299287126/files/doc_financials/annual/2015-Letter-to-Shareholders.PDF (ORCH-ONE-WAY-DOOR-1)

### securego.io

- https://securego.io/docs/rules/g201-g202.html (GO-GORM-PARAMETERIZED-QUERIES-1, GO-SQL-PARAMETERIZED-1)

### securitylab.github.com

- https://securitylab.github.com/resources/github-actions-building-blocks/ (CICD-PIN-THIRD-PARTY-ACTIONS-1)
- https://securitylab.github.com/resources/github-actions-preventing-pwn-requests/ (CICD-NO-SECRETS-ON-FORK-PR-1)

### semgrep.dev

- https://semgrep.dev/ (CICD-SEMGREP-SECURITY-SCAN-1)
- https://semgrep.dev/docs/getting-started/ (CICD-SEMGREP-SECURITY-SCAN-1)
- https://semgrep.dev/docs/semgrep-pro-vs-oss (CICD-SEMGREP-SECURITY-SCAN-1)
- https://semgrep.dev/pricing/ (CICD-SEMGREP-SECURITY-SCAN-1)

### site.mockito.org

- https://site.mockito.org/javadoc/current/org/mockito/Mockito.html (JAVA-TESTING-MOCK-BOUNDARIES-1)

### slsa.dev

- https://slsa.dev/spec/v1.0/provenance (CICD-BUILD-PROVENANCE-1)

### spotbugs.readthedocs.io

- https://spotbugs.readthedocs.io/en/stable/bugDescriptions.html#de-method-might-ignore-exception-de-might-ignore (JAVA-EXCEPTION-HANDLING-1)
- https://spotbugs.readthedocs.io/en/stable/bugDescriptions.html#iju-assert-method-invoked-from-run-method (JAVA-TESTING-DETERMINISTIC-1)
- https://spotbugs.readthedocs.io/en/stable/bugDescriptions.html#odr-method-may-fail-to-close-database-resource-on-exception-odr-open-database-resource (JAVA-RESOURCE-MANAGEMENT-1)
- https://spotbugs.readthedocs.io/en/stable/bugDescriptions.html#os-method-may-fail-to-close-stream-on-exception-os-open-stream (JAVA-RESOURCE-MANAGEMENT-1)

### sre.google

- https://sre.google/sre-book/monitoring-distributed-systems/ (ORCH-OUTPUT-DIGEST-1, ORCH-TIERED-ESCALATION-1)

### tanstack.com

- https://tanstack.com/query/latest/docs/framework/react/overview (UI-QUERY-LIBRARY-1)
- https://tanstack.com/table/latest/docs/introduction (RUST-HEADLESS-CORE-1)

### testing.googleblog.com

- https://testing.googleblog.com/2010/12/test-sizes.html (TESTING-FAST-UNIT-TESTS-1)
- https://testing.googleblog.com/2013/08/testing-on-toilet-test-behavior-not.html (TESTING-BEHAVIOR-NOT-IMPLEMENTATION-1)
- https://testing.googleblog.com/2014/10/testing-on-toilet-writing-descriptive.html (TESTING-AS-DOCUMENTATION-1)
- https://testing.googleblog.com/2016/05/flaky-tests-at-google-and-how-we.html (TESTING-DETERMINISTIC-1)
- https://testing.googleblog.com/2019/12/testing-on-toilet-tests-too-dry-make.html (TESTING-ARRANGE-ACT-ASSERT-1, TESTING-ONE-ASSERTION-PER-TEST-1)
- https://testing.googleblog.com/2020/08/code-coverage-best-practices.html (ORCH-NEW-PATH-TESTS-1)

### tokio.rs

- https://tokio.rs/tokio/tutorial (RUST-DOMAIN-5)
- https://tokio.rs/tokio/tutorial/channels (RUST-TOKIO-BOUNDED-CHANNELS-1)
- https://tokio.rs/tokio/tutorial/select (RUST-TOKIO-CANCELLATION-SAFE-SELECTS-1)
- https://tokio.rs/tokio/tutorial/shared-state (RUST-TOKIO-NO-STD-MUTEX-ACROSS-AWAIT-1)

### trunkbaseddevelopment.com

- https://trunkbaseddevelopment.com/feature-flags/ (PROC-FEATURE-FLAGS-1)

### web.dev

- https://web.dev/articles/optimize-cls (UI-IMAGE-COMPONENT-1)

### www.amazon.com

- https://www.amazon.com/Implementing-Domain-Driven-Design-Vaughn-Vernon/dp/0321834577 (ARCH-REPO-PER-AGGREGATE-1)

### www.betterspecs.org

- https://www.betterspecs.org/ (RUBY-TESTING-AAA-STRUCTURE-1, RUBY-TESTING-DESCRIBE-NAMING-1, RUBY-TESTING-FACTORIES-OVER-FIXTURES-1, RUBY-TESTING-MOCK-AT-BOUNDARY-1)

### www.cisa.gov

- https://www.cisa.gov/known-exploited-vulnerabilities-catalog (SEC-NO-KNOWN-VULNERABLE-RUNTIME-1)

### www.cisecurity.org

- https://www.cisecurity.org/benchmark/amazon_web_services (IAC-TERRAFORM-DATABASE-EXPOSURE-1, IAC-TERRAFORM-NETWORK-EXPOSURE-1, IAC-TERRAFORM-PUBLIC-BUCKET-1, IAC-TERRAFORM-WILDCARD-IAM-POLICY-1)

### www.codewithjason.com

- https://www.codewithjason.com/difference-system-specs-feature-specs/ (RUBY-TESTING-INTEGRATION-LOCATION-1)

### www.cognitect.com

- https://www.cognitect.com/blog/2011/11/15/documenting-architecture-decisions (ORCH-CONTEXT-OVERRIDE-1, SPIRIT-DOC-DECISIONS-1)

### www.conventionalcommits.org

- https://www.conventionalcommits.org/ (PROCESS-CONVENTIONAL-COMMIT-1)

### www.edpb.europa.eu

- https://www.edpb.europa.eu/our-work-tools/our-documents/guidelines/guidelines-052020-consent-under-regulation-2016679_en (UI-CONSENT-GATED-1)

### www.fastruby.io

- https://www.fastruby.io/blog/rspec/debug/how-to-debug-non-deterministic-specs.html (RUBY-TESTING-DETERMINISTIC-NO-FLAKY-1)
- https://www.fastruby.io/blog/testing/the-aaa-pattern-writing-robust-tests-for-any-project-with-confidence.html (RUBY-TESTING-AAA-STRUCTURE-1)

### www.gobeyond.dev

- https://www.gobeyond.dev/standard-package-layout/ (GO-HANDLER-SERVICE-REPOSITORY-1)

### www.manning.com

- https://www.manning.com/books/dependency-injection-principles-practices-patterns (ARCH-SERVICE-DI-1)

### www.mountaingoatsoftware.com

- https://www.mountaingoatsoftware.com/blog/the-forgotten-layer-of-the-test-automation-pyramid (TESTING-PYRAMID-1)

### www.oreilly.com

- https://www.oreilly.com/library/view/building-evolutionary-architectures/9781491986356/ (ORCH-CONFORMANCE-1)
- https://www.oreilly.com/library/view/infrastructure-as-code/9781098114664/ (ARCH-IAC-1)

### www.pcisecuritystandards.org

- https://www.pcisecuritystandards.org/document_library/ (ARCH-NO-PAN-STORAGE-1)

### www.prisma.io

- https://www.prisma.io/docs/orm/prisma-client/queries/pagination (ARCH-BOUNDED-LIST-READS-1)

### www.rfc-editor.org

- https://www.rfc-editor.org/rfc/rfc3339#section-4.1 (UI-UTC-DATES-1)
- https://www.rfc-editor.org/rfc/rfc3339.html (ARCH-UTC-TIMESTAMPS-1)
- https://www.rfc-editor.org/rfc/rfc9110.html#section-17.9 (ARCH-NO-SECRETS-IN-URL-1)
- https://www.rfc-editor.org/rfc/rfc9457.html (ARCH-STRUCTURED-ERRORS-1, GO-WEB-STRUCTURED-ERROR-RESPONSES-1)

### www.rubydoc.info

- https://www.rubydoc.info/gems/rubocop-rspec/RuboCop/Cop/RSpec/ContextWording (RUBY-TESTING-DESCRIBE-NAMING-1)
- https://www.rubydoc.info/gems/rubocop-rspec/RuboCop/Cop/RSpec/DescribeClass (RUBY-TESTING-DESCRIBE-NAMING-1)
- https://www.rubydoc.info/gems/rubocop-rspec/RuboCop/Cop/RSpec/SpecFilePathFormat (RUBY-TESTING-UNIT-FILE-LOCATION-1)
- https://www.rubydoc.info/gems/rubocop-rspec/RuboCop/Cop/RSpec/VerifiedDoubles (RUBY-TESTING-MOCK-AT-BOUNDARY-1)

### www.sea-ql.org

- https://www.sea-ql.org/SeaORM/docs/advanced-query/custom-joins/ (RUST-ENTITIES-11)
- https://www.sea-ql.org/SeaORM/docs/advanced-query/transaction/ (RUST-SEAORM-INTRA-AGGREGATE-TX-1)
- https://www.sea-ql.org/SeaORM/docs/generate-entity/entity-format/ (RUST-ENTITIES-1, RUST-ENTITIES-3, RUST-ENTITIES-5, RUST-ENTITIES-6, RUST-ENTITIES-7)
- https://www.sea-ql.org/SeaORM/docs/generate-entity/enumeration/ (RUST-ENTITIES-12)
- https://www.sea-ql.org/SeaORM/docs/relation/complex-relations/ (RUST-ENTITIES-11, RUST-ENTITIES-9)
- https://www.sea-ql.org/SeaORM/docs/relation/one-to-many/ (RUST-ENTITIES-10, RUST-ENTITIES-4)
- https://www.sea-ql.org/SeaORM/docs/relation/one-to-one/ (RUST-ENTITIES-4)

### www.smashingmagazine.com

- https://www.smashingmagazine.com/2024/05/hidden-vs-disabled-ux/ (PROC-HIDE-DEAD-END-1)

### www.w3.org

- https://www.w3.org/TR/trace-context/ (ARCH-OBSERVABILITY-CORRELATION-ID-1)

### www.wiley.com

- https://www.wiley.com/en-us/Pattern+Oriented+Software+Architecture,+Volume+1,+A+System+of+Patterns-p-9780471958697 (ARCH-STRICT-LAYERING-1)

### xunit.net

- https://xunit.net/docs/shared-context (CSHARP-TESTING-DETERMINISTIC-NO-FLAKY-1, CSHARP-TESTING-XUNIT-CONSTRUCTOR-ISOLATION-1)

### xunitpatterns.com

- http://xunitpatterns.com/Erratic%20Test.html (TESTING-DETERMINISTIC-1)
- http://xunitpatterns.com/Four%20Phase%20Test.html (TESTING-ARRANGE-ACT-ASSERT-1)
- http://xunitpatterns.com/Fragile%20Test.html (TESTING-BEHAVIOR-NOT-IMPLEMENTATION-1)
- http://xunitpatterns.com/Goals%20of%20Test%20Automation.html (TESTING-AS-DOCUMENTATION-1)
- http://xunitpatterns.com/Principles%20of%20Test%20Automation.html (TESTING-ONE-ASSERTION-PER-TEST-1)
- http://xunitpatterns.com/Slow%20Tests.html (TESTING-FAST-UNIT-TESTS-1)
