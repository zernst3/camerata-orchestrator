# Sources not opened: sweep 1

Read on 2026-12-22 and tried a second time the same day, after more hosts were allowed. 122 cited addresses on 61 hosts stay without a replacement. A rule that cites one of them is never CURRENT.

## Hosts to allow

```
api.rubyonrails.org
arxiv.org
blog.cleancoder.com
cbea.ms
cloud.google.com
codeql.github.com
commitlint.js.org
continuousdelivery.com
datatracker.ietf.org
deepmind.google
devblogs.microsoft.com
developer.hashicorp.com
developer.paypal.com
developers.google.com
diataxis.fr
docs.aws.amazon.com
docs.ruby-lang.org
docs.stripe.com
dora.dev
endoflife.date
git-scm.com
github.com
google.aip.dev
guides.rubyonrails.org
handlebarsjs.com
jinja.palletsprojects.com
lexi-lambda.github.io
llvm.org
martinfowler.com
mozilla.github.io
nvd.nist.gov
nvie.com
osv.dev
owasp.org
postgrest.org
pugjs.org
research.google
s2.q4cdn.com
securitylab.github.com
semgrep.dev
slsa.dev
sre.google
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

### cloud.google.com

- https://cloud.google.com/storage/docs/public-access-prevention: IAC-TERRAFORM-PUBLIC-BUCKET-1

### codeql.github.com

- https://codeql.github.com/: CICD-CODEQL-SECURITY-SCAN-1

### commitlint.js.org

- https://commitlint.js.org/: PROCESS-ADO-LINK-1

### continuousdelivery.com

- https://continuousdelivery.com/: ORCH-ENV-GATED-QUALITY-1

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

### docs.ruby-lang.org

- https://docs.ruby-lang.org/en/master/ERB.html: SEC-NO-UNSAFE-HTML-SINK-1

### docs.stripe.com

- https://docs.stripe.com/api/idempotent_requests: ARCH-IDEMPOTENCY-KEYS-1
- https://docs.stripe.com/payments/accept-a-payment?platform=web&ui=elements: ARCH-SERVER-COMPUTED-AMOUNT-1
- https://docs.stripe.com/webhooks#best-practices: ARCH-PAYMENT-RECONCILIATION-1
- https://docs.stripe.com/webhooks#handle-duplicate-events: ARCH-WEBHOOK-EVENT-DEDUP-1

### dora.dev

- https://dora.dev/: ORCH-ENV-GATED-QUALITY-1

### endoflife.date

- https://endoflife.date/: SEC-NO-END-OF-LIFE-RUNTIME-1

### git-scm.com

- https://git-scm.com/docs/gitworkflows: ARCH-TRUNK-SYNC-1

### github.com

- https://github.com/github/codeql-cli-binaries/blob/main/LICENSE.md: CICD-CODEQL-SECURITY-SCAN-1
- https://github.com/handlebars-lang/handlebars.js/blob/master/spec/basic.js: SEC-NO-UNSAFE-HTML-SINK-1
- https://github.com/mde/ejs/blob/main/README.md: SEC-NO-UNSAFE-HTML-SINK-1
- https://github.com/zizmorcore/zizmor: CICD-PIN-THIRD-PARTY-ACTIONS-1

### google.aip.dev

- https://google.aip.dev/158: ARCH-CURSOR-PAGINATION-1

### guides.rubyonrails.org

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

### nvd.nist.gov

- https://nvd.nist.gov/developers/vulnerabilities: SEC-NO-KNOWN-VULNERABLE-RUNTIME-1

### nvie.com

- https://nvie.com/posts/a-successful-git-branching-model/: PROCESS-BRANCH-NAMING-1

### osv.dev

- https://osv.dev/: CICD-DEPENDENCY-AUDIT-1

### owasp.org

- https://owasp.org/Top10/A06_2021-Vulnerable_and_Outdated_Components/: SEC-NO-END-OF-LIFE-RUNTIME-1 SEC-NO-KNOWN-VULNERABLE-RUNTIME-1
- https://owasp.org/www-community/vulnerabilities/Deserialization_of_untrusted_data: SEC-NO-UNSAFE-DESERIALIZATION-1
- https://owasp.org/www-project-application-security-verification-standard/: ARCH-SERVER-AUTHZ-1

### postgrest.org

- https://postgrest.org/en/stable/references/api/tables_views.html#operators: SEC-NO-QUERY-GRAMMAR-INJECTION-1

### pugjs.org

- https://pugjs.org/language/code.html: SEC-NO-UNSAFE-HTML-SINK-1
- https://pugjs.org/language/interpolation.html: SEC-NO-UNSAFE-HTML-SINK-1

### research.google

- https://research.google/pubs/modern-code-review-a-case-study-at-google/: ORCH-PREREVIEW-1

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

## Refused addresses read at the same publisher in another place

19 cited addresses were refused too, but another page or the current release of the same publisher holds the text. The queue files name the replacement and keep the old address in the field cited.

### commitlint.js.org

- https://commitlint.js.org/: PROCESS-COMMIT-DOC-1 PROCESS-CONVENTIONAL-COMMIT-1

### csrc.nist.gov

- https://csrc.nist.gov/pubs/sp/800/53/r5/upd1/final: IAC-TERRAFORM-ENCRYPTION-AT-REST-1 IAC-TERRAFORM-WILDCARD-IAM-POLICY-1

### docs.rs

- https://docs.rs/axum/latest/axum/extract/struct.Path.html: ARCH-TYPED-PATH-PARAMS-1
- https://docs.rs/tokio/latest/tokio/process/struct.Command.html#method.kill_on_drop: ARCH-RESOURCE-LIFECYCLE-1

### docs.sqlfluff.com

- https://docs.sqlfluff.com/en/stable/reference/rules.html#sqlfluff.rules.sphinx.Rule_PG01: PROC-CI-MIGRATION-HYGIENE-1

### docs.stripe.com

- https://docs.stripe.com/api/versioning: ARCH-API-VERSIONING-1
- https://docs.stripe.com/currencies#zero-decimal: ARCH-CURRENCY-CONSISTENCY-1
- https://docs.stripe.com/webhooks#verify-official-libraries: ARCH-WEBHOOK-SIGNATURE-VERIFICATION-1

### github.com

- https://github.com/google/osv-scanner: CICD-DEPENDENCY-AUDIT-1
- https://github.com/jest-community/eslint-plugin-jest/blob/main/docs/rules/expect-expect.md: TESTING-MEANINGFUL-ASSERTION-1
- https://github.com/microsoft/api-guidelines/blob/master/Guidelines.md: ARCH-API-VERSIONING-1
- https://github.com/ossf/scorecard/blob/main/docs/checks.md#token-permissions: CICD-LEAST-PRIVILEGE-TOKEN-1

### google.github.io

- https://google.github.io/osv-scanner/: CICD-DEPENDENCY-AUDIT-1
- https://google.github.io/osv-scanner/usage/: CICD-DEPENDENCY-AUDIT-1

### guides.rubyonrails.org

- https://guides.rubyonrails.org/active_record_querying.html#eager-loading-associations: SQL-DB-NPLUSONE-1

### owasp.org

- https://owasp.org/API-Security/editions/2023/en/0xa1-broken-object-level-authorization/: ARCH-REFUND-AUTHORIZATION-1
- https://owasp.org/API-Security/editions/2023/en/0xa4-unrestricted-resource-consumption/: ARCH-BOUNDED-LIST-READS-1

### rules.sonarsource.com

- https://rules.sonarsource.com/java/RSPEC-2699/: TESTING-MEANINGFUL-ASSERTION-1

### tanstack.com

- https://tanstack.com/query/latest/docs/framework/react/overview: UI-QUERY-LIBRARY-1
