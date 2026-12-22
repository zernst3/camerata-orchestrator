# Sources not reachable from here: sweep 1

Read on 2026-12-22. 190 addresses on 80 hosts were refused by the network settings of the session. They are cited by the rules named behind each address. A rule can still be CURRENT when another opened page settled it: the queue files show which pages were used.

## Hosts to allow

```
api.rubyonrails.org
arxiv.org
blog.cleancoder.com
cbea.ms
cheatsheetseries.owasp.org
cloud.google.com
codeql.github.com
commitlint.js.org
continuousdelivery.com
csrc.nist.gov
datatracker.ietf.org
deepmind.google
devblogs.microsoft.com
developer.hashicorp.com
developer.mozilla.org
developer.paypal.com
developers.google.com
diataxis.fr
docs.aws.amazon.com
docs.djangoproject.com
docs.github.com
docs.python.org
docs.rs
docs.ruby-lang.org
docs.sqlfluff.com
docs.stripe.com
dora.dev
endoflife.date
eslint.org
expressjs.com
fastapi.tiangolo.com
flask.palletsprojects.com
git-scm.com
github.com
google.aip.dev
google.github.io
guides.rubyonrails.org
handlebarsjs.com
jinja.palletsprojects.com
lexi-lambda.github.io
llvm.org
martinfowler.com
mozilla.github.io
nextjs.org
nvd.nist.gov
nvie.com
osv.dev
owasp.org
postgrest.org
pugjs.org
react.dev
research.google
rules.sonarsource.com
s2.q4cdn.com
securitylab.github.com
semgrep.dev
slsa.dev
sre.google
supabase.com
tanstack.com
testing.googleblog.com
trunkbaseddevelopment.com
web.dev
www.amazon.com
www.cisa.gov
www.cisecurity.org
www.cognitect.com
www.conventionalcommits.org
www.edpb.europa.eu
www.manning.com
www.mountaingoatsoftware.com
www.oreilly.com
www.pcisecuritystandards.org
www.postgresql.org
www.prisma.io
www.rfc-editor.org
www.smashingmagazine.com
www.w3.org
www.wiley.com
xunitpatterns.com
```

## Addresses and the rules that cite them

### api.rubyonrails.org

- https://api.rubyonrails.org/classes/ActionView/Helpers/OutputSafetyHelper.html: SEC-NO-UNSAFE-HTML-SINK-1
- https://api.rubyonrails.org/classes/String.html: SEC-NO-UNSAFE-HTML-SINK-1

### arxiv.org

- https://arxiv.org/abs/2404.13076: ORCH-REVIEWER-SPLIT-1

### blog.cleancoder.com

- https://blog.cleancoder.com/uncle-bob/2012/08/13/the-clean-architecture.html: ARCH-NO-CROSS-BOUNDARY-IMPORTS-1

### cbea.ms

- https://cbea.ms/git-commit/: PROCESS-COMMIT-DOC-1

### cheatsheetseries.owasp.org

- https://cheatsheetseries.owasp.org/cheatsheets/Authorization_Cheat_Sheet.html: ARCH-FETCH-THEN-AUTHORIZE-1
- https://cheatsheetseries.owasp.org/cheatsheets/CI_CD_Security_Cheat_Sheet.html: CICD-LEAST-PRIVILEGE-TOKEN-1 CICD-PRIVILEGED-DEPLOY-GATE-1
- https://cheatsheetseries.owasp.org/cheatsheets/Cross-Site_Request_Forgery_Prevention_Cheat_Sheet.html: SEC-CSRF-SERVER-RENDERED-FORMS-1
- https://cheatsheetseries.owasp.org/cheatsheets/Cross_Site_Scripting_Prevention_Cheat_Sheet.html: SEC-NO-UNSAFE-HTML-SINK-1
- https://cheatsheetseries.owasp.org/cheatsheets/Cryptographic_Storage_Cheat_Sheet.html: SEC-NO-WEAK-TOKEN-RANDOMNESS-1
- https://cheatsheetseries.owasp.org/cheatsheets/Deserialization_Cheat_Sheet.html: SEC-NO-UNSAFE-DESERIALIZATION-1
- https://cheatsheetseries.owasp.org/cheatsheets/Error_Handling_Cheat_Sheet.html: ARCH-NO-LEAKY-ERROR-DETAILS-1
- https://cheatsheetseries.owasp.org/cheatsheets/HTML5_Security_Cheat_Sheet.html#local-storage: UI-AUTH-TOKEN-STORAGE-1
- https://cheatsheetseries.owasp.org/cheatsheets/Input_Validation_Cheat_Sheet.html: ARCH-BOUNDARY-VALIDATION-1
- https://cheatsheetseries.owasp.org/cheatsheets/Logging_Cheat_Sheet.html: ARCH-OBSERVABILITY-CORRELATION-ID-1 ARCH-OBSERVABILITY-LOG-CONSISTENCY-1 ARCH-OBSERVABILITY-SILENT-FAILURE-1 ARCH-PAYMENT-RECONCILIATION-1 SEC-NO-SENSITIVE-DATA-IN-LOGS-1 SQL-AUDIT-COLUMNS-1 SQL-FK-CASCADE-FINANCIAL-1 SQL-PRIVILEGED-WRITE-AUDIT-1
- https://cheatsheetseries.owasp.org/cheatsheets/Logging_Vocabulary_Cheat_Sheet.html: ARCH-OBSERVABILITY-LOG-CONSISTENCY-1 SEC-NO-SENSITIVE-DATA-IN-LOGS-1
- https://cheatsheetseries.owasp.org/cheatsheets/OS_Command_Injection_Defense_Cheat_Sheet.html: SEC-NO-COMMAND-INJECTION-1
- https://cheatsheetseries.owasp.org/cheatsheets/REST_Security_Cheat_Sheet.html: ARCH-WEBHOOK-SIGNATURE-VERIFICATION-1 SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1
- https://cheatsheetseries.owasp.org/cheatsheets/SQL_Injection_Prevention_Cheat_Sheet.html: SEC-NO-RAW-SQL-CONCAT-1
- https://cheatsheetseries.owasp.org/cheatsheets/Secrets_Management_Cheat_Sheet.html: ARCH-IAC-1 CICD-SECRETS-VIA-SECRETS-STORE-1 SEC-NO-HARDCODED-SECRETS-1 SEC-NO-SECRET-FILE-1
- https://cheatsheetseries.owasp.org/cheatsheets/Session_Management_Cheat_Sheet.html: ARCH-NO-STORE-SENSITIVE-RESPONSES-1 UI-AUTH-TOKEN-STORAGE-1
- https://cheatsheetseries.owasp.org/cheatsheets/Transport_Layer_Security_Cheat_Sheet.html: SEC-NO-DISABLED-TLS-1
- https://cheatsheetseries.owasp.org/cheatsheets/Unvalidated_Redirects_and_Forwards_Cheat_Sheet.html: SEC-NO-OPEN-REDIRECT-1

### cloud.google.com

- https://cloud.google.com/storage/docs/public-access-prevention: IAC-TERRAFORM-PUBLIC-BUCKET-1

### codeql.github.com

- https://codeql.github.com/: CICD-CODEQL-SECURITY-SCAN-1

### commitlint.js.org

- https://commitlint.js.org/: PROCESS-ADO-LINK-1 PROCESS-COMMIT-DOC-1 PROCESS-CONVENTIONAL-COMMIT-1

### continuousdelivery.com

- https://continuousdelivery.com/: ORCH-ENV-GATED-QUALITY-1

### csrc.nist.gov

- https://csrc.nist.gov/pubs/sp/800/53/r5/upd1/final: IAC-TERRAFORM-ENCRYPTION-AT-REST-1 IAC-TERRAFORM-WILDCARD-IAM-POLICY-1

### datatracker.ietf.org

- https://datatracker.ietf.org/doc/draft-ietf-httpapi-idempotency-key-header/: ARCH-IDEMPOTENCY-KEYS-1
- https://datatracker.ietf.org/doc/html/draft-ietf-oauth-security-topics: ARCH-TOKEN-REFRESH-ROTATION-1
- https://datatracker.ietf.org/doc/html/rfc6749#section-10.4: ARCH-TOKEN-REFRESH-ROTATION-1

### deepmind.google

- https://deepmind.google/discover/blog/specification-gaming-the-flip-side-of-ai-ingenuity/: AGENTIC-NO-TEST-TAMPER-1

### devblogs.microsoft.com

- https://devblogs.microsoft.com/devops/release-flow-how-we-do-branching-on-the-vsts-team/: ARCH-TRIGGER-ENV-1

### developer.hashicorp.com

- https://developer.hashicorp.com/terraform/language/backend/s3: IAC-TERRAFORM-REMOTE-STATE-1
- https://developer.hashicorp.com/terraform/language/manage-sensitive-data: IAC-TERRAFORM-REMOTE-STATE-1
- https://developer.hashicorp.com/terraform/language/meta-arguments/lifecycle: IAC-TERRAFORM-DELETION-PROTECTION-1
- https://developer.hashicorp.com/terraform/language/state/locking: IAC-TERRAFORM-REMOTE-STATE-1

### developer.mozilla.org

- https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/CORS: SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1
- https://developer.mozilla.org/en-US/docs/Web/HTTP/Headers/Cache-Control#no-store: ARCH-NO-STORE-SENSITIVE-RESPONSES-1
- https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/Intl/DateTimeFormat: UI-UTC-DATES-1

### developer.paypal.com

- https://developer.paypal.com/api/rest/webhooks/rest/: ARCH-WEBHOOK-EVENT-DEDUP-1

### developers.google.com

- https://developers.google.com/machine-learning/crash-course/classification/accuracy-precision-recall: ORCH-PRECISION-RECALL-1

### diataxis.fr

- https://diataxis.fr/: PROC-STORY-DOCS-1

### docs.aws.amazon.com

- https://docs.aws.amazon.com/AmazonRDS/latest/UserGuide/Overview.Encryption.html: IAC-TERRAFORM-ENCRYPTION-AT-REST-1
- https://docs.aws.amazon.com/AmazonRDS/latest/UserGuide/USER_DeleteInstance.html: IAC-TERRAFORM-DELETION-PROTECTION-1
- https://docs.aws.amazon.com/AmazonRDS/latest/UserGuide/USER_VPC.WorkingWithRDSInstanceinaVPC.html: IAC-TERRAFORM-DATABASE-EXPOSURE-1
- https://docs.aws.amazon.com/AmazonS3/latest/userguide/ServerLogs.html: IAC-TERRAFORM-ACCESS-LOGGING-1
- https://docs.aws.amazon.com/AmazonS3/latest/userguide/access-control-block-public-access.html: IAC-TERRAFORM-PUBLIC-BUCKET-1
- https://docs.aws.amazon.com/IAM/latest/UserGuide/best-practices.html: IAC-TERRAFORM-WILDCARD-IAM-POLICY-1
- https://docs.aws.amazon.com/elasticloadbalancing/latest/application/load-balancer-access-logs.html: IAC-TERRAFORM-ACCESS-LOGGING-1
- https://docs.aws.amazon.com/securityhub/latest/userguide/ec2-controls.html: IAC-TERRAFORM-ENCRYPTION-AT-REST-1 IAC-TERRAFORM-NETWORK-EXPOSURE-1
- https://docs.aws.amazon.com/securityhub/latest/userguide/elb-controls.html: IAC-TERRAFORM-ACCESS-LOGGING-1
- https://docs.aws.amazon.com/securityhub/latest/userguide/iam-controls.html: IAC-TERRAFORM-WILDCARD-IAM-POLICY-1
- https://docs.aws.amazon.com/securityhub/latest/userguide/rds-controls.html: IAC-TERRAFORM-DATABASE-EXPOSURE-1 IAC-TERRAFORM-DELETION-PROTECTION-1 IAC-TERRAFORM-ENCRYPTION-AT-REST-1
- https://docs.aws.amazon.com/securityhub/latest/userguide/s3-controls.html: IAC-TERRAFORM-ACCESS-LOGGING-1 IAC-TERRAFORM-PUBLIC-BUCKET-1
- https://docs.aws.amazon.com/vpc/latest/userguide/security-group-rules.html: IAC-TERRAFORM-NETWORK-EXPOSURE-1

### docs.djangoproject.com

- https://docs.djangoproject.com/en/5.2/topics/db/optimization/: SQL-DB-NPLUSONE-1

### docs.github.com

- https://docs.github.com/en/actions/learn-github-actions/contexts#github-context: PROCESS-BRANCH-NAMING-1
- https://docs.github.com/en/actions/security-guides/automatic-token-authentication#permissions-for-the-github_token: CICD-LEAST-PRIVILEGE-TOKEN-1
- https://docs.github.com/en/actions/security-guides/security-hardening-for-github-actions#using-third-party-actions: CICD-PIN-THIRD-PARTY-ACTIONS-1
- https://docs.github.com/en/actions/security-guides/using-secrets-in-github-actions#storing-secrets: CICD-NO-SECRET-LOGGING-1
- https://docs.github.com/en/actions/using-workflows/events-that-trigger-workflows#pull_request_target: CICD-NO-SECRETS-ON-FORK-PR-1

### docs.python.org

- https://docs.python.org/3/library/decimal.html: ARCH-EXACT-DECIMALS-1

### docs.rs

- https://docs.rs/axum/latest/axum/extract/struct.Path.html: ARCH-TYPED-PATH-PARAMS-1
- https://docs.rs/tokio/latest/tokio/process/struct.Command.html#method.kill_on_drop: ARCH-RESOURCE-LIFECYCLE-1

### docs.ruby-lang.org

- https://docs.ruby-lang.org/en/master/ERB.html: SEC-NO-UNSAFE-HTML-SINK-1

### docs.sqlfluff.com

- https://docs.sqlfluff.com/en/stable/reference/rules.html#sqlfluff.rules.sphinx.Rule_PG01: PROC-CI-MIGRATION-HYGIENE-1

### docs.stripe.com

- https://docs.stripe.com/api/idempotent_requests: ARCH-IDEMPOTENCY-KEYS-1
- https://docs.stripe.com/api/versioning: ARCH-API-VERSIONING-1
- https://docs.stripe.com/currencies#zero-decimal: ARCH-CURRENCY-CONSISTENCY-1
- https://docs.stripe.com/payments/accept-a-payment?platform=web&ui=elements: ARCH-SERVER-COMPUTED-AMOUNT-1
- https://docs.stripe.com/webhooks#best-practices: ARCH-PAYMENT-RECONCILIATION-1
- https://docs.stripe.com/webhooks#handle-duplicate-events: ARCH-WEBHOOK-EVENT-DEDUP-1
- https://docs.stripe.com/webhooks#verify-official-libraries: ARCH-WEBHOOK-SIGNATURE-VERIFICATION-1

### dora.dev

- https://dora.dev/: ORCH-ENV-GATED-QUALITY-1

### endoflife.date

- https://endoflife.date/: SEC-NO-END-OF-LIFE-RUNTIME-1

### eslint.org

- https://eslint.org/docs/latest/rules/max-lines: SPIRIT-FILE-SIZE-1

### expressjs.com

- https://expressjs.com/en/5x/guide/using-middleware/: ARCH-MIDDLEWARE-FIRST-1

### fastapi.tiangolo.com

- https://fastapi.tiangolo.com/tutorial/path-params/: ARCH-TYPED-PATH-PARAMS-1

### flask.palletsprojects.com

- https://flask.palletsprojects.com/en/stable/templating/: SEC-NO-UNSAFE-HTML-SINK-1

### git-scm.com

- https://git-scm.com/docs/gitworkflows: ARCH-TRUNK-SYNC-1

### github.com

- https://github.com/github/codeql-cli-binaries/blob/main/LICENSE.md: CICD-CODEQL-SECURITY-SCAN-1
- https://github.com/google/osv-scanner: CICD-DEPENDENCY-AUDIT-1
- https://github.com/handlebars-lang/handlebars.js/blob/master/spec/basic.js: SEC-NO-UNSAFE-HTML-SINK-1
- https://github.com/jest-community/eslint-plugin-jest/blob/main/docs/rules/expect-expect.md: TESTING-MEANINGFUL-ASSERTION-1
- https://github.com/mde/ejs/blob/main/README.md: SEC-NO-UNSAFE-HTML-SINK-1
- https://github.com/microsoft/api-guidelines/blob/master/Guidelines.md: ARCH-API-VERSIONING-1
- https://github.com/ossf/scorecard/blob/main/docs/checks.md#token-permissions: CICD-LEAST-PRIVILEGE-TOKEN-1
- https://github.com/zizmorcore/zizmor: CICD-PIN-THIRD-PARTY-ACTIONS-1

### google.aip.dev

- https://google.aip.dev/158: ARCH-CURSOR-PAGINATION-1

### google.github.io

- https://google.github.io/osv-scanner/: CICD-DEPENDENCY-AUDIT-1
- https://google.github.io/osv-scanner/usage/: CICD-DEPENDENCY-AUDIT-1

### guides.rubyonrails.org

- https://guides.rubyonrails.org/active_record_querying.html#eager-loading-associations: SQL-DB-NPLUSONE-1
- https://guides.rubyonrails.org/active_support_core_extensions.html: SEC-NO-UNSAFE-HTML-SINK-1

### handlebarsjs.com

- https://handlebarsjs.com/guide/expressions.html: SEC-NO-UNSAFE-HTML-SINK-1

### jinja.palletsprojects.com

- https://jinja.palletsprojects.com/en/stable/api/: SEC-NO-UNSAFE-HTML-SINK-1
- https://jinja.palletsprojects.com/en/stable/templates/: SEC-NO-UNSAFE-HTML-SINK-1

### lexi-lambda.github.io

- https://lexi-lambda.github.io/blog/2019/11/05/parse-don-t-validate/: ARCH-BOUNDARY-VALIDATION-1 ARCH-FETCH-THEN-AUTHORIZE-1

### llvm.org

- https://llvm.org/docs/DeveloperPolicy.html: PROC-REGRESSION-TEST-1

### martinfowler.com

- https://martinfowler.com/articles/evodb.html: ARCH-EXPAND-CONTRACT-1
- https://martinfowler.com/articles/feature-toggles.html: PROC-FEATURE-FLAGS-1
- https://martinfowler.com/articles/injection.html: ARCH-SERVICE-DI-1
- https://martinfowler.com/articles/practical-test-pyramid.html: TESTING-PYRAMID-1
- https://martinfowler.com/articles/practical-test-pyramid.html#TheImportanceOfDecoupling: TESTING-BEHAVIOR-NOT-IMPLEMENTATION-1
- https://martinfowler.com/articles/practical-test-pyramid.html#WriteTests: TESTING-DETERMINISTIC-1 TESTING-FAST-UNIT-TESTS-1 TESTING-ONE-ASSERTION-PER-TEST-1
- https://martinfowler.com/bliki/GivenWhenThen.html: TESTING-ARRANGE-ACT-ASSERT-1 TESTING-AS-DOCUMENTATION-1
- https://martinfowler.com/bliki/LocalDTO.html: ARCH-API-DTOS-1
- https://martinfowler.com/bliki/ParallelChange.html: ARCH-EXPAND-CONTRACT-1
- https://martinfowler.com/bliki/TestPyramid.html: TESTING-PYRAMID-1
- https://martinfowler.com/eaaCatalog/: ARCH-STRICT-LAYERING-1
- https://martinfowler.com/eaaCatalog/dataTransferObject.html: ARCH-API-DTOS-1
- https://martinfowler.com/eaaCatalog/money.html: ARCH-EXACT-DECIMALS-1
- https://martinfowler.com/eaaCatalog/repository.html: ARCH-REPO-PER-AGGREGATE-1 ARCH-REPO-RETURNS-DOMAIN-1
- https://martinfowler.com/eaaCatalog/serviceLayer.html: ARCH-HANDLER-NO-DB-1
- https://martinfowler.com/eaaCatalog/unitOfWork.html: ARCH-EXPLICIT-TX-1

### mozilla.github.io

- https://mozilla.github.io/nunjucks/templating.html: SEC-NO-UNSAFE-HTML-SINK-1

### nextjs.org

- https://nextjs.org/docs/messages/no-img-element: UI-IMAGE-COMPONENT-1

### nvd.nist.gov

- https://nvd.nist.gov/developers/vulnerabilities: SEC-NO-KNOWN-VULNERABLE-RUNTIME-1

### nvie.com

- https://nvie.com/posts/a-successful-git-branching-model/: PROCESS-BRANCH-NAMING-1

### osv.dev

- https://osv.dev/: CICD-DEPENDENCY-AUDIT-1

### owasp.org

- https://owasp.org/API-Security/editions/2023/en/0xa1-broken-object-level-authorization/: ARCH-REFUND-AUTHORIZATION-1
- https://owasp.org/API-Security/editions/2023/en/0xa4-unrestricted-resource-consumption/: ARCH-BOUNDED-LIST-READS-1
- https://owasp.org/Top10/A06_2021-Vulnerable_and_Outdated_Components/: SEC-NO-END-OF-LIFE-RUNTIME-1 SEC-NO-KNOWN-VULNERABLE-RUNTIME-1
- https://owasp.org/www-community/vulnerabilities/Deserialization_of_untrusted_data: SEC-NO-UNSAFE-DESERIALIZATION-1
- https://owasp.org/www-project-api-security/: ARCH-RESPONSE-FIELD-PROJECTION-1
- https://owasp.org/www-project-application-security-verification-standard/: ARCH-SERVER-AUTHZ-1

### postgrest.org

- https://postgrest.org/en/stable/references/api/tables_views.html#operators: SEC-NO-QUERY-GRAMMAR-INJECTION-1

### pugjs.org

- https://pugjs.org/language/code.html: SEC-NO-UNSAFE-HTML-SINK-1
- https://pugjs.org/language/interpolation.html: SEC-NO-UNSAFE-HTML-SINK-1

### react.dev

- https://react.dev/learn/choosing-the-state-structure: UI-STATE-SHAPE-1
- https://react.dev/learn/reusing-logic-with-custom-hooks: UI-SHARED-PRIMITIVE-1
- https://react.dev/learn/you-might-not-need-an-effect: UI-STATE-SHAPE-1
- https://react.dev/reference/react-dom/components/common#dangerously-setting-the-inner-html: SEC-NO-UNSAFE-HTML-SINK-1

### research.google

- https://research.google/pubs/modern-code-review-a-case-study-at-google/: ORCH-PREREVIEW-1

### rules.sonarsource.com

- https://rules.sonarsource.com/java/RSPEC-2699/: TESTING-MEANINGFUL-ASSERTION-1

### s2.q4cdn.com

- https://s2.q4cdn.com/299287126/files/doc_financials/annual/2015-Letter-to-Shareholders.PDF: ORCH-ONE-WAY-DOOR-1

### securitylab.github.com

- https://securitylab.github.com/resources/github-actions-building-blocks/: CICD-PIN-THIRD-PARTY-ACTIONS-1
- https://securitylab.github.com/resources/github-actions-preventing-pwn-requests/: CICD-NO-SECRETS-ON-FORK-PR-1

### semgrep.dev

- https://semgrep.dev/: CICD-SEMGREP-SECURITY-SCAN-1
- https://semgrep.dev/docs/getting-started/: CICD-SEMGREP-SECURITY-SCAN-1
- https://semgrep.dev/docs/semgrep-pro-vs-oss: CICD-SEMGREP-SECURITY-SCAN-1
- https://semgrep.dev/pricing/: CICD-SEMGREP-SECURITY-SCAN-1

### slsa.dev

- https://slsa.dev/spec/v1.0/provenance: CICD-BUILD-PROVENANCE-1

### sre.google

- https://sre.google/sre-book/monitoring-distributed-systems/: ORCH-OUTPUT-DIGEST-1 ORCH-TIERED-ESCALATION-1

### supabase.com

- https://supabase.com/docs/guides/api/api-keys: SEC-NO-VENDOR-TOKEN-1
- https://supabase.com/docs/guides/database/connecting-to-postgres: SEC-NO-VENDOR-TOKEN-1
- https://supabase.com/docs/reference/javascript/range: ARCH-BOUNDED-LIST-READS-1

### tanstack.com

- https://tanstack.com/query/latest/docs/framework/react/overview: UI-QUERY-LIBRARY-1

### testing.googleblog.com

- https://testing.googleblog.com/2010/12/test-sizes.html: TESTING-FAST-UNIT-TESTS-1
- https://testing.googleblog.com/2013/08/testing-on-toilet-test-behavior-not.html: TESTING-BEHAVIOR-NOT-IMPLEMENTATION-1
- https://testing.googleblog.com/2014/10/testing-on-toilet-writing-descriptive.html: TESTING-AS-DOCUMENTATION-1
- https://testing.googleblog.com/2016/05/flaky-tests-at-google-and-how-we.html: TESTING-DETERMINISTIC-1
- https://testing.googleblog.com/2019/12/testing-on-toilet-tests-too-dry-make.html: TESTING-ARRANGE-ACT-ASSERT-1 TESTING-ONE-ASSERTION-PER-TEST-1
- https://testing.googleblog.com/2020/08/code-coverage-best-practices.html: ORCH-NEW-PATH-TESTS-1

### trunkbaseddevelopment.com

- https://trunkbaseddevelopment.com/feature-flags/: PROC-FEATURE-FLAGS-1

### web.dev

- https://web.dev/articles/optimize-cls: UI-IMAGE-COMPONENT-1

### www.amazon.com

- https://www.amazon.com/Implementing-Domain-Driven-Design-Vaughn-Vernon/dp/0321834577: ARCH-REPO-PER-AGGREGATE-1

### www.cisa.gov

- https://www.cisa.gov/known-exploited-vulnerabilities-catalog: SEC-NO-KNOWN-VULNERABLE-RUNTIME-1

### www.cisecurity.org

- https://www.cisecurity.org/benchmark/amazon_web_services: IAC-TERRAFORM-DATABASE-EXPOSURE-1 IAC-TERRAFORM-NETWORK-EXPOSURE-1 IAC-TERRAFORM-PUBLIC-BUCKET-1 IAC-TERRAFORM-WILDCARD-IAM-POLICY-1

### www.cognitect.com

- https://www.cognitect.com/blog/2011/11/15/documenting-architecture-decisions: ORCH-CONTEXT-OVERRIDE-1 SPIRIT-DOC-DECISIONS-1

### www.conventionalcommits.org

- https://www.conventionalcommits.org/: PROCESS-CONVENTIONAL-COMMIT-1

### www.edpb.europa.eu

- https://www.edpb.europa.eu/our-work-tools/our-documents/guidelines/guidelines-052020-consent-under-regulation-2016679_en: UI-CONSENT-GATED-1

### www.manning.com

- https://www.manning.com/books/dependency-injection-principles-practices-patterns: ARCH-SERVICE-DI-1

### www.mountaingoatsoftware.com

- https://www.mountaingoatsoftware.com/blog/the-forgotten-layer-of-the-test-automation-pyramid: TESTING-PYRAMID-1

### www.oreilly.com

- https://www.oreilly.com/library/view/building-evolutionary-architectures/9781491986356/: ORCH-CONFORMANCE-1
- https://www.oreilly.com/library/view/infrastructure-as-code/9781098114664/: ARCH-IAC-1

### www.pcisecuritystandards.org

- https://www.pcisecuritystandards.org/document_library/: ARCH-NO-PAN-STORAGE-1

### www.postgresql.org

- https://www.postgresql.org/docs/current/datatype-datetime.html: ARCH-UTC-TIMESTAMPS-1 SQL-TIMESTAMPTZ-1
- https://www.postgresql.org/docs/current/datatype-enum.html: SQL-ENUM-TEXT-CONSTRAINT-1
- https://www.postgresql.org/docs/current/datatype-numeric.html: SQL-MONEY-FLOAT-1
- https://www.postgresql.org/docs/current/ddl-constraints.html: SQL-DB-INDEX-1 SQL-ENUM-TEXT-CONSTRAINT-1 SQL-FK-CASCADE-FINANCIAL-1 SQL-INVARIANTS-CONSTRAINTS-1
- https://www.postgresql.org/docs/current/indexes-intro.html: SQL-DB-INDEX-1 SQL-DB-INDEX-2
- https://www.postgresql.org/docs/current/indexes-partial.html: SQL-SOFT-DELETE-PARTIAL-INDEX-1
- https://www.postgresql.org/docs/current/pgstatstatements.html: SQL-DB-INDEX-2
- https://www.postgresql.org/docs/current/sql-createtable.html: PROC-CI-MIGRATION-HYGIENE-1
- https://www.postgresql.org/docs/current/using-explain.html: SQL-DB-INDEX-2

### www.prisma.io

- https://www.prisma.io/docs/orm/prisma-client/queries/pagination: ARCH-BOUNDED-LIST-READS-1

### www.rfc-editor.org

- https://www.rfc-editor.org/rfc/rfc3339#section-4.1: UI-UTC-DATES-1
- https://www.rfc-editor.org/rfc/rfc3339.html: ARCH-UTC-TIMESTAMPS-1
- https://www.rfc-editor.org/rfc/rfc9110.html#section-17.9: ARCH-NO-SECRETS-IN-URL-1
- https://www.rfc-editor.org/rfc/rfc9457.html: ARCH-STRUCTURED-ERRORS-1

### www.smashingmagazine.com

- https://www.smashingmagazine.com/2024/05/hidden-vs-disabled-ux/: PROC-HIDE-DEAD-END-1

### www.w3.org

- https://www.w3.org/TR/trace-context/: ARCH-OBSERVABILITY-CORRELATION-ID-1

### www.wiley.com

- https://www.wiley.com/en-us/Pattern+Oriented+Software+Architecture,+Volume+1,+A+System+of+Patterns-p-9780471958697: ARCH-STRICT-LAYERING-1

### xunitpatterns.com

- http://xunitpatterns.com/Erratic%20Test.html: TESTING-DETERMINISTIC-1
- http://xunitpatterns.com/Four%20Phase%20Test.html: TESTING-ARRANGE-ACT-ASSERT-1
- http://xunitpatterns.com/Fragile%20Test.html: TESTING-BEHAVIOR-NOT-IMPLEMENTATION-1
- http://xunitpatterns.com/Goals%20of%20Test%20Automation.html: TESTING-AS-DOCUMENTATION-1
- http://xunitpatterns.com/Principles%20of%20Test%20Automation.html: TESTING-ONE-ASSERTION-PER-TEST-1
- http://xunitpatterns.com/Slow%20Tests.html: TESTING-FAST-UNIT-TESTS-1
