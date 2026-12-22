# Addresses that sweep 3 could not reach, Q1 2027

From the third sweep of issue #1221 on 2026-12-22: 197 addresses on 52 hosts. **None of them is called dead.** The
session's network settings refuse the host, so nothing is known about the page itself. For most rules a
released package of the same publisher was read instead and is named in the rule's record.

An address of owasp.org/Top10 is allowed itself but redirects to top10.owasp.org, which is the host to allow.

## Hosts to allow, most addresses first

| Host | Addresses | Rules |
|---|---|---|
| docs.rs | 25 | 23 |
| doc.rust-lang.org | 17 | 13 |
| go.dev | 15 | 18 |
| github.com | 13 | 9 |
| guides.rubyonrails.org | 11 | 12 |
| dioxuslabs.com | 9 | 8 |
| docs.spring.io | 7 | 9 |
| martinfowler.com | 7 | 7 |
| www.sea-ql.org | 7 | 11 |
| pmd.github.io | 6 | 6 |
| rust-lang.github.io | 6 | 7 |
| gorm.io | 5 | 5 |
| brakemanscanner.org | 4 | 3 |
| spotbugs.readthedocs.io | 4 | 3 |
| tokio.rs | 4 | 4 |
| www.rubydoc.info | 4 | 3 |
| checkstyle.org | 3 | 2 |
| find-sec-bugs.github.io | 3 | 2 |
| grpc.io | 3 | 4 |
| maven.apache.org | 3 | 2 |
| rules.sonarsource.com | 3 | 2 |
| docs.junit.org | 2 | 4 |
| docs.rubocop.org | 2 | 4 |
| gin-gonic.com | 2 | 2 |
| nexte.st | 2 | 1 |
| rspec.info | 2 | 3 |
| rubystyle.guide | 2 | 2 |
| www.fastruby.io | 2 | 2 |
| api.rubyonrails.org | 1 | 1 |
| assertj.github.io | 1 | 1 |
| atomicdesign.bradfrost.com | 1 | 1 |
| docs.oracle.com | 1 | 1 |
| errorprone.info | 1 | 1 |
| evilmartians.com | 1 | 1 |
| github.blog | 1 | 1 |
| go-proverbs.github.io | 1 | 1 |
| golangci-lint.run | 1 | 5 |
| google.github.io | 1 | 1 |
| grafana.com | 1 | 1 |
| guide.elm-lang.org | 1 | 1 |
| javadoc.io | 1 | 1 |
| lexi-lambda.github.io | 1 | 1 |
| owasp.org | 1 | 1 |
| rspec.rubystyle.guide | 1 | 2 |
| securego.io | 1 | 2 |
| site.mockito.org | 1 | 1 |
| tanstack.com | 1 | 1 |
| www.betterspecs.org | 1 | 4 |
| www.codewithjason.com | 1 | 1 |
| www.gobeyond.dev | 1 | 1 |
| www.rfc-editor.org | 1 | 1 |
| xunit.net | 1 | 2 |

## Addresses and the rules that cite them

- <https://api.rubyonrails.org/classes/ActiveSupport/Concern.html>: RUBY-CONCERNS-JUDICIOUSLY-1
- <https://assertj.github.io/doc/>: JAVA-TESTING-ASSERTIONS-ASSERTJ-1
- <https://atomicdesign.bradfrost.com/chapter-2/>: RUST-DIOXUS-14
- <https://brakemanscanner.org/docs/warning_types/dangerous_eval/>: RUBY-AVOID-EVAL-SEND-1
- <https://brakemanscanner.org/docs/warning_types/dangerous_send/>: RUBY-AVOID-EVAL-SEND-1
- <https://brakemanscanner.org/docs/warning_types/mass_assignment/>: RUBY-RAILS-STRONG-PARAMS-1
- <https://brakemanscanner.org/docs/warning_types/sql_injection/>: RUBY-RAILS-NO-STRING-SQL-1
- <https://checkstyle.org/checks/blocks/emptycatchblock.html>: JAVA-EXCEPTION-HANDLING-1
- <https://checkstyle.org/checks/design/finalclass.html>: JAVA-IMMUTABILITY-FINAL-1
- <https://checkstyle.org/checks/design/visibilitymodifier.html>: JAVA-IMMUTABILITY-FINAL-1
- <https://dioxuslabs.com/learn/0.6/essentials/async/>: RUST-DIOXUS-6
- <https://dioxuslabs.com/learn/0.6/essentials/state/>: RUST-DIOXUS-3
- <https://dioxuslabs.com/learn/0.6/guides/fullstack/>: RUST-DIOXUS-11
- <https://dioxuslabs.com/learn/0.6/guides/fullstack/server_functions>: RUST-DIOXUS-9
- <https://dioxuslabs.com/learn/0.6/reference/components>: RUST-DIOXUS-2
- <https://dioxuslabs.com/learn/0.6/reference/context>: RUST-DIOXUS-4
- <https://dioxuslabs.com/learn/0.6/reference/event_handlers>: RUST-DIOXUS-7
- <https://dioxuslabs.com/learn/0.6/reference/rsx>: RUST-DIOXUS-8
- <https://dioxuslabs.com/learn/0.6/reference/use_resource>: RUST-DIOXUS-6
- <https://doc.rust-lang.org/book/ch07-00-managing-growing-projects-with-packages-crates-and-modules.html>: RUST-DOMAIN-1
- <https://doc.rust-lang.org/book/ch09-02-recoverable-errors-with-result.html>: RUST-DOMAIN-4, RUST-DOMAIN-6
- <https://doc.rust-lang.org/book/ch09-03-to-panic-or-not-to-panic.html>: RUST-NO-UNWRAP-1
- <https://doc.rust-lang.org/book/ch10-02-traits.html>: RUST-TESTING-5
- <https://doc.rust-lang.org/book/ch11-01-writing-tests.html>: RUST-TESTING-3, RUST-TESTING-4
- <https://doc.rust-lang.org/book/ch11-02-running-tests.html>: RUST-TESTING-6
- <https://doc.rust-lang.org/book/ch11-03-test-organization.html>: RUST-TESTING-1, RUST-TESTING-2
- <https://doc.rust-lang.org/book/ch14-02-publishing-to-crates-io.html#making-useful-documentation-comments>: RUST-TESTING-7
- <https://doc.rust-lang.org/book/ch17-00-async-await.html>: RUST-DOMAIN-5
- <https://doc.rust-lang.org/clippy/lint_configuration.html>: RUST-NO-UNWRAP-1
- <https://doc.rust-lang.org/reference/attributes/testing.html>: RUST-TESTING-1
- <https://doc.rust-lang.org/reference/items/modules.html>: RUST-DOMAIN-1
- <https://doc.rust-lang.org/rust-by-example/generics/new_types.html>: RUST-DOMAIN-2
- <https://doc.rust-lang.org/rust-by-example/testing/doc_testing.html>: RUST-TESTING-7
- <https://doc.rust-lang.org/rust-by-example/testing/integration_testing.html>: RUST-TESTING-2
- <https://doc.rust-lang.org/rust-by-example/testing/unit_testing.html>: RUST-TESTING-1, RUST-TESTING-4
- <https://doc.rust-lang.org/rustdoc/write-documentation/documentation-tests.html>: RUST-TESTING-7
- <https://docs.junit.org/5.14.1/writing-tests/annotations.html>: JAVA-TESTING-AAA-STRUCTURE-1, JAVA-TESTING-DETERMINISTIC-1, JAVA-TESTING-INTEGRATION-TEST-LOCATION-1
- <https://docs.junit.org/6.0.2/writing-tests/display-names.html>: JAVA-TESTING-NAMING-1
- <https://docs.oracle.com/en/java/javase/21/docs/api/java.base/java/util/Optional.html>: JAVA-OPTIONAL-OVER-NULL-1
- <https://docs.rs/axum/latest/axum/>: RUST-AXUM-HANDLERS-THIN-DELEGATE-1
- <https://docs.rs/axum/latest/axum/extract/index.html>: RUST-AXUM-EXTRACTORS-VALIDATE-1
- <https://docs.rs/axum/latest/axum/extract/index.html#building-extractors-that-rely-on-other-extractors>: RUST-AXUM-EXTRACTORS-VALIDATE-1
- <https://docs.rs/axum/latest/axum/extract/struct.DefaultBodyLimit.html>: RUST-AXUM-TIMEOUT-LIMITS-1
- <https://docs.rs/axum/latest/axum/extract/struct.State.html>: RUST-AXUM-STATE-SHARED-DEPS-1
- <https://docs.rs/axum/latest/axum/middleware/index.html>: RUST-AXUM-MIDDLEWARE-TOWER-1
- <https://docs.rs/axum/latest/axum/response/index.html>: RUST-AXUM-TYPED-ERROR-RESPONSE-1
- <https://docs.rs/axum/latest/axum/struct.Router.html>: RUST-AXUM-STATE-SHARED-DEPS-1
- <https://docs.rs/dioxus/latest/dioxus/prelude/fn.use_effect.html>: RUST-DIOXUS-5
- <https://docs.rs/mockall/latest/mockall/>: RUST-TESTING-5
- <https://docs.rs/sea-orm/latest/sea_orm/>: RUST-SEAORM-RAW-SQL-ESCAPE-1
- <https://docs.rs/sea-orm/latest/sea_orm/derive.DeriveActiveEnum.html>: RUST-ENTITIES-12
- <https://docs.rs/sea-orm/latest/sea_orm/derive.DeriveEntityModel.html>: RUST-ENTITIES-1, RUST-ENTITIES-13, RUST-ENTITIES-2
- <https://docs.rs/sqlx/latest/sqlx/macro.migrate.html>: RUST-SQLX-MIGRATIONS-CHECKED-IN-1
- <https://docs.rs/sqlx/latest/sqlx/macro.query.html>: RUST-SQLX-COMPILE-CHECKED-QUERIES-1
- <https://docs.rs/sqlx/latest/sqlx/pool/struct.Pool.html>: RUST-SQLX-CONNECTION-POOL-SIZED-1
- <https://docs.rs/sqlx/latest/sqlx/pool/struct.PoolOptions.html>: RUST-SQLX-CONNECTION-POOL-SIZED-1
- <https://docs.rs/sqlx/latest/sqlx/struct.Transaction.html>: RUST-SQLX-TRANSACTIONS-MULTI-WRITE-1
- <https://docs.rs/thiserror/latest/thiserror/>: RUST-DOMAIN-4
- <https://docs.rs/tokio/latest/tokio/macro.select.html>: RUST-TOKIO-CANCELLATION-SAFE-SELECTS-1
- <https://docs.rs/tokio/latest/tokio/sync/mpsc/index.html>: RUST-TOKIO-BOUNDED-CHANNELS-1
- <https://docs.rs/tokio/latest/tokio/sync/struct.Mutex.html>: RUST-TOKIO-NO-STD-MUTEX-ACROSS-AWAIT-1
- <https://docs.rs/tokio/latest/tokio/task/fn.spawn_blocking.html>: RUST-TOKIO-NO-BLOCKING-IN-ASYNC-1
- <https://docs.rs/tokio/latest/tokio/task/struct.JoinSet.html>: RUST-TOKIO-STRUCTURED-CONCURRENCY-JOINSET-1
- <https://docs.rs/tower-http/latest/tower_http/timeout/index.html>: RUST-AXUM-TIMEOUT-LIMITS-1
- <https://docs.rubocop.org/rubocop-rspec/latest/cops_rspec.html>: RUBY-TESTING-AAA-STRUCTURE-1, RUBY-TESTING-DESCRIBE-NAMING-1, RUBY-TESTING-DETERMINISTIC-NO-FLAKY-1
- <https://docs.rubocop.org/rubocop/cops_metrics.html#metricsmethodlength>: RUBY-SMALL-METHODS-1
- <https://docs.spring.io/spring-boot/reference/features/external-config.html#features.external-config.typesafe-configuration-properties>: JAVA-SPRING-CONFIGURATION-PROPERTIES-1
- <https://docs.spring.io/spring-data/jpa/reference/jpa/query-methods.html#jpa.entity-graph>: JAVA-SPRING-NO-NPLUS1-FETCH-JOIN-1
- <https://docs.spring.io/spring-framework/reference/core/beans/classpath-scanning.html>: JAVA-SPRING-LAYERED-ARCHITECTURE-1, JAVA-SPRING-THIN-CONTROLLERS-1
- <https://docs.spring.io/spring-framework/reference/core/beans/dependencies/factory-collaborators.html>: JAVA-SPRING-CONSTRUCTOR-INJECTION-1
- <https://docs.spring.io/spring-framework/reference/data-access/transaction/declarative/annotations.html>: JAVA-SPRING-LAYERED-ARCHITECTURE-1, JAVA-SPRING-TRANSACTIONAL-SERVICE-LAYER-1
- <https://docs.spring.io/spring-framework/reference/web/webmvc/mvc-controller/ann-validation.html>: JAVA-SPRING-DTO-BOUNDARY-1, JAVA-SPRING-VALID-REQUEST-VALIDATION-1
- <https://docs.spring.io/spring-security/reference/servlet/authorization/method-security.html>: JAVA-SPRING-METHOD-SECURITY-1
- <https://errorprone.info/bugpattern/StreamResourceLeak>: JAVA-RESOURCE-MANAGEMENT-1
- <https://evilmartians.com/chronicles/flaky-tests-be-gone-long-lasting-relief-chronic-ci-retry-irritation>: RUBY-TESTING-DETERMINISTIC-NO-FLAKY-1
- <https://find-sec-bugs.github.io/bugs.htm#HARD_CODE_KEY>: JAVA-NO-HARDCODED-SECRETS-1
- <https://find-sec-bugs.github.io/bugs.htm#HARD_CODE_PASSWORD>: JAVA-NO-HARDCODED-SECRETS-1
- <https://find-sec-bugs.github.io/bugs.htm#SQL_INJECTION_JDBC>: JAVA-SQL-PARAMETERIZED-1
- <https://gin-gonic.com/en/docs/binding/binding-and-validation/>: GO-WEB-REQUEST-BINDING-VALIDATION-1
- <https://gin-gonic.com/en/docs/middleware/using-middleware/>: GO-WEB-MIDDLEWARE-CROSS-CUTTING-1
- <https://github.blog/engineering/architecture-optimization/delivering-octicons-with-svg/>: RUST-DIOXUS-12
- <https://github.com/anthropics/anthropic-sdk-typescript>: AI-APP-NO-BROWSER-PROVIDER-CALLS-1
- <https://github.com/devlooped/moq>: CSHARP-TESTING-MOCK-AT-BOUNDARY-1
- <https://github.com/flyerhzm/bullet>: RUBY-RAILS-EAGER-LOAD-1
- <https://github.com/gitleaks/gitleaks>: RUBY-RAILS-NO-SECRETS-IN-CODE-1
- <https://github.com/go-playground/validator>: GO-WEB-REQUEST-BINDING-VALIDATION-1
- <https://github.com/google-gemini/deprecated-generative-ai-js/blob/main/src/gen-ai.ts>: AI-APP-NO-BROWSER-PROVIDER-CALLS-1
- <https://github.com/googleapis/js-genai>: AI-APP-NO-BROWSER-PROVIDER-CALLS-1
- <https://github.com/launchbadge/sqlx/blob/main/README.md>: RUST-SQLX-COMPILE-CHECKED-QUERIES-1
- <https://github.com/openai/openai-node>: AI-APP-NO-BROWSER-PROVIDER-CALLS-1
- <https://github.com/rspec/rspec-mocks>: RUBY-TESTING-MOCK-AT-BOUNDARY-1
- <https://github.com/rubocop/rubocop/blob/master/lib/rubocop/cop/style/frozen_string_literal_comment.rb>: RUBY-FROZEN-STRING-LITERAL-1
- <https://github.com/thoughtbot/factory_bot>: RUBY-TESTING-FACTORIES-OVER-FIXTURES-1
- <https://github.com/thoughtbot/factory_bot/blob/main/GETTING_STARTED.md>: RUBY-TESTING-FACTORIES-OVER-FIXTURES-1
- <https://go-proverbs.github.io/>: GO-SMALL-INTERFACES-1
- <https://go.dev/blog/go1.13-errors>: GO-ERROR-WRAPPING-WITH-FMT-W-1
- <https://go.dev/blog/slog>: GO-LOGGING-STRUCTURED-1
- <https://go.dev/doc/articles/race_detector>: GO-NO-GOROUTINE-GLOBALS-1, PROC-PR-CONCURRENCY-1
- <https://go.dev/doc/code#Testing>: GO-TESTING-COLOCATED-TEST-FILES-1
- <https://go.dev/doc/effective_go#defer>: GO-GOROUTINE-LEAKS-DEFER-CLEANUP-1
- <https://go.dev/doc/effective_go#goroutines>: GO-NO-GOROUTINE-GLOBALS-1
- <https://go.dev/doc/effective_go#interfaces_and_types>: GO-ACCEPT-INTERFACES-RETURN-STRUCTS-1, GO-SMALL-INTERFACES-1, GO-TESTING-MOCK-AT-INTERFACE-BOUNDARY-1
- <https://go.dev/doc/effective_go#names>: GO-PACKAGE-BOUNDARIES-CLEAR-1
- <https://go.dev/doc/go1.4#internalpackages>: GO-PACKAGE-BOUNDARIES-CLEAR-1
- <https://go.dev/wiki/CodeReviewComments#contexts>: GO-CONTEXT-PROPAGATION-1, GO-GORM-CONTEXT-QUERIES-1, GO-GRPC-CONTEXT-DEADLINES-1, GO-WEB-HANDLER-TIMEOUTS-1
- <https://go.dev/wiki/CodeReviewComments#goroutine-lifetimes>: GO-GOROUTINE-LEAKS-DEFER-CLEANUP-1, GO-GRPC-STREAMING-CLEANUP-1
- <https://go.dev/wiki/CodeReviewComments#handle-errors>: GO-ERRORS-MUST-BE-CHECKED-1
- <https://go.dev/wiki/CodeReviewComments#interfaces>: GO-ACCEPT-INTERFACES-RETURN-STRUCTS-1, GO-TESTING-MOCK-AT-INTERFACE-BOUNDARY-1
- <https://go.dev/wiki/TableDrivenTests>: GO-TESTING-TABLE-DRIVEN-T-RUN-1
- <https://go.dev/wiki/TestComments>: GO-TESTING-HELPER-T-HELPER-1, GO-TESTING-TABLE-DRIVEN-T-RUN-1
- <https://golangci-lint.run/docs/linters/>: GO-CONTEXT-PROPAGATION-1, GO-ERRORS-MUST-BE-CHECKED-1, GO-TESTING-BLACK-BOX-PKG-TEST-1, GO-TESTING-DETERMINISTIC-NO-TIME-SLEEP-1, GO-TESTING-HELPER-T-HELPER-1
- <https://google.github.io/styleguide/javaguide.html#s6.2-caught-exceptions>: JAVA-EXCEPTION-HANDLING-1
- <https://gorm.io/docs/context.html>: GO-GORM-CONTEXT-QUERIES-1
- <https://gorm.io/docs/migration.html>: GO-GORM-MIGRATIONS-MANAGED-1
- <https://gorm.io/docs/preload.html>: GO-GORM-NO-N-PLUS-ONE-1
- <https://gorm.io/docs/sql_builder.html>: GO-GORM-PARAMETERIZED-QUERIES-1
- <https://gorm.io/docs/transactions.html>: GO-GORM-TRANSACTIONS-MULTI-WRITE-1
- <https://grafana.com/blog/2024/02/09/how-i-write-http-services-in-go-after-13-years/>: GO-HANDLER-SERVICE-REPOSITORY-1
- <https://grpc.io/docs/guides/deadlines/>: GO-GRPC-CONTEXT-DEADLINES-1
- <https://grpc.io/docs/guides/status-codes/>: GO-GRPC-STATUS-CODES-CORRECT-1
- <https://grpc.io/docs/languages/go/basics/>: GO-GRPC-PROTO-GENERATED-IMMUTABLE-1, GO-GRPC-STREAMING-CLEANUP-1
- <https://guide.elm-lang.org/architecture/>: RUST-PURE-STATE-TRANSITIONS-1
- <https://guides.rubyonrails.org/action_controller_overview.html>: RUBY-RAILS-SKINNY-CONTROLLERS-1
- <https://guides.rubyonrails.org/action_controller_overview.html#strong-parameters>: RUBY-RAILS-MODEL-VALIDATIONS-1, RUBY-RAILS-STRONG-PARAMS-1
- <https://guides.rubyonrails.org/active_job_basics.html>: RUBY-RAILS-BACKGROUND-JOBS-1
- <https://guides.rubyonrails.org/active_record_querying.html#eager-loading-associations>: RUBY-RAILS-EAGER-LOAD-1
- <https://guides.rubyonrails.org/active_record_querying.html#scopes>: RUBY-RAILS-SCOPES-1
- <https://guides.rubyonrails.org/active_record_validations.html>: RUBY-RAILS-MODEL-VALIDATIONS-1
- <https://guides.rubyonrails.org/engines.html#concerns>: RUBY-CONCERNS-JUDICIOUSLY-1
- <https://guides.rubyonrails.org/security.html#cross-site-request-forgery-csrf>: RUBY-RAILS-CSRF-1
- <https://guides.rubyonrails.org/security.html#custom-credentials>: RUBY-RAILS-NO-SECRETS-IN-CODE-1
- <https://guides.rubyonrails.org/security.html#sql-injection>: RUBY-RAILS-NO-STRING-SQL-1
- <https://guides.rubyonrails.org/testing.html>: RUBY-TESTING-INTEGRATION-LOCATION-1, RUBY-TESTING-UNIT-FILE-LOCATION-1
- <https://javadoc.io/doc/org.mockito/mockito-core/latest/org/mockito/Mockito.html>: JAVA-TESTING-MOCK-BOUNDARIES-1
- <https://lexi-lambda.github.io/blog/2019/11/05/parse-don-t-validate/>: RUST-DIOXUS-13
- <https://martinfowler.com/articles/consumerDrivenContracts.html>: INTEGRATION-API-CONTRACT-1
- <https://martinfowler.com/articles/nonDeterminism.html>: JAVA-TESTING-DETERMINISTIC-1
- <https://martinfowler.com/bliki/MonolithFirst.html>: ARCH-MONOLITH-FIRST-1
- <https://martinfowler.com/eaaCatalog/dataMapper.html>: RUST-MAPPER-1
- <https://martinfowler.com/eaaCatalog/repository.html>: GO-HANDLER-SERVICE-REPOSITORY-1
- <https://martinfowler.com/eaaCatalog/unitOfWork.html>: RUST-DOMAIN-7
- <https://martinfowler.com/eaaDev/PresentationModel.html>: RUST-HEADLESS-CORE-1
- <https://maven.apache.org/guides/introduction/introduction-to-the-standard-directory-layout.html>: JAVA-TESTING-UNIT-TEST-LOCATION-1
- <https://maven.apache.org/surefire/maven-failsafe-plugin/examples/inclusion-exclusion.html>: JAVA-TESTING-INTEGRATION-TEST-LOCATION-1
- <https://maven.apache.org/surefire/maven-surefire-plugin/examples/inclusion-exclusion.html>: JAVA-TESTING-UNIT-TEST-LOCATION-1
- <https://nexte.st/book/how-it-works.html>: RUST-TESTING-6
- <https://nexte.st/book/retries.html>: RUST-TESTING-6
- <https://owasp.org/Top10/A01_2021-Broken_Access_Control/>: INTEGRATION-AUTH-SEAM-1
- <https://pmd.github.io/pmd/pmd_rules_java_bestpractices.html#systemprintln>: JAVA-LOGGING-STRUCTURED-1
- <https://pmd.github.io/pmd/pmd_rules_java_bestpractices.html#unittestcontainstoomanyasserts>: JAVA-TESTING-AAA-STRUCTURE-1
- <https://pmd.github.io/pmd/pmd_rules_java_bestpractices.html#unittestshouldincludeassert>: JAVA-TESTING-AAA-STRUCTURE-1, JAVA-TESTING-ASSERTIONS-ASSERTJ-1
- <https://pmd.github.io/pmd/pmd_rules_java_bestpractices.html#unittestshouldusetestannotation>: JAVA-TESTING-NAMING-1
- <https://pmd.github.io/pmd/pmd_rules_java_design.html#excessivepubliccount>: JAVA-SMALL-INTERFACES-1
- <https://pmd.github.io/pmd/pmd_rules_java_design.html#loosepackagecoupling>: JAVA-PACKAGE-BY-FEATURE-1
- <https://rspec.info/features/3-12/rspec-mocks/verifying-doubles/>: RUBY-TESTING-MOCK-AT-BOUNDARY-1
- <https://rspec.info/features/6-0/rspec-rails/directory-structure/>: RUBY-TESTING-INTEGRATION-LOCATION-1, RUBY-TESTING-UNIT-FILE-LOCATION-1
- <https://rspec.rubystyle.guide/>: RUBY-TESTING-AAA-STRUCTURE-1, RUBY-TESTING-DESCRIBE-NAMING-1
- <https://rubystyle.guide/#magic-comments>: RUBY-FROZEN-STRING-LITERAL-1
- <https://rubystyle.guide/#short-methods>: RUBY-SMALL-METHODS-1
- <https://rules.sonarsource.com/csharp/RSPEC-2068/>: CSHARP-NO-HARDCODED-SECRETS-1
- <https://rules.sonarsource.com/csharp/RSPEC-2486/>: CSHARP-NO-SWALLOWED-EXCEPTIONS-1
- <https://rules.sonarsource.com/csharp/rspec-2068/>: CSHARP-NO-HARDCODED-SECRETS-1
- <https://rust-lang.github.io/api-guidelines/dependability.html>: RUST-DOMAIN-3
- <https://rust-lang.github.io/api-guidelines/interoperability.html>: RUST-DOMAIN-4, RUST-DOMAIN-6
- <https://rust-lang.github.io/api-guidelines/naming.html>: RUST-TESTING-3
- <https://rust-lang.github.io/api-guidelines/type-safety.html>: RUST-DIOXUS-13, RUST-DOMAIN-2, RUST-DOMAIN-3
- <https://rust-lang.github.io/rust-clippy/master/index.html#tests_outside_test_module>: RUST-TESTING-3
- <https://rust-lang.github.io/rust-clippy/master/index.html#unwrap_used>: RUST-NO-UNWRAP-1
- <https://securego.io/docs/rules/g201-g202.html>: GO-GORM-PARAMETERIZED-QUERIES-1, GO-SQL-PARAMETERIZED-1
- <https://site.mockito.org/javadoc/current/org/mockito/Mockito.html>: JAVA-TESTING-MOCK-BOUNDARIES-1
- <https://spotbugs.readthedocs.io/en/stable/bugDescriptions.html#de-method-might-ignore-exception-de-might-ignore>: JAVA-EXCEPTION-HANDLING-1
- <https://spotbugs.readthedocs.io/en/stable/bugDescriptions.html#iju-assert-method-invoked-from-run-method>: JAVA-TESTING-DETERMINISTIC-1
- <https://spotbugs.readthedocs.io/en/stable/bugDescriptions.html#odr-method-may-fail-to-close-database-resource-on-exception-odr-open-database-resource>: JAVA-RESOURCE-MANAGEMENT-1
- <https://spotbugs.readthedocs.io/en/stable/bugDescriptions.html#os-method-may-fail-to-close-stream-on-exception-os-open-stream>: JAVA-RESOURCE-MANAGEMENT-1
- <https://tanstack.com/table/latest/docs/introduction>: RUST-HEADLESS-CORE-1
- <https://tokio.rs/tokio/tutorial>: RUST-DOMAIN-5
- <https://tokio.rs/tokio/tutorial/channels>: RUST-TOKIO-BOUNDED-CHANNELS-1
- <https://tokio.rs/tokio/tutorial/select>: RUST-TOKIO-CANCELLATION-SAFE-SELECTS-1
- <https://tokio.rs/tokio/tutorial/shared-state>: RUST-TOKIO-NO-STD-MUTEX-ACROSS-AWAIT-1
- <https://www.betterspecs.org/>: RUBY-TESTING-AAA-STRUCTURE-1, RUBY-TESTING-DESCRIBE-NAMING-1, RUBY-TESTING-FACTORIES-OVER-FIXTURES-1, RUBY-TESTING-MOCK-AT-BOUNDARY-1
- <https://www.codewithjason.com/difference-system-specs-feature-specs/>: RUBY-TESTING-INTEGRATION-LOCATION-1
- <https://www.fastruby.io/blog/rspec/debug/how-to-debug-non-deterministic-specs.html>: RUBY-TESTING-DETERMINISTIC-NO-FLAKY-1
- <https://www.fastruby.io/blog/testing/the-aaa-pattern-writing-robust-tests-for-any-project-with-confidence.html>: RUBY-TESTING-AAA-STRUCTURE-1
- <https://www.gobeyond.dev/standard-package-layout/>: GO-HANDLER-SERVICE-REPOSITORY-1
- <https://www.rfc-editor.org/rfc/rfc9457.html>: GO-WEB-STRUCTURED-ERROR-RESPONSES-1
- <https://www.rubydoc.info/gems/rubocop-rspec/RuboCop/Cop/RSpec/ContextWording>: RUBY-TESTING-DESCRIBE-NAMING-1
- <https://www.rubydoc.info/gems/rubocop-rspec/RuboCop/Cop/RSpec/DescribeClass>: RUBY-TESTING-DESCRIBE-NAMING-1
- <https://www.rubydoc.info/gems/rubocop-rspec/RuboCop/Cop/RSpec/SpecFilePathFormat>: RUBY-TESTING-UNIT-FILE-LOCATION-1
- <https://www.rubydoc.info/gems/rubocop-rspec/RuboCop/Cop/RSpec/VerifiedDoubles>: RUBY-TESTING-MOCK-AT-BOUNDARY-1
- <https://www.sea-ql.org/SeaORM/docs/advanced-query/custom-joins/>: RUST-ENTITIES-11
- <https://www.sea-ql.org/SeaORM/docs/advanced-query/transaction/>: RUST-SEAORM-INTRA-AGGREGATE-TX-1
- <https://www.sea-ql.org/SeaORM/docs/generate-entity/entity-format/>: RUST-ENTITIES-1, RUST-ENTITIES-3, RUST-ENTITIES-5, RUST-ENTITIES-6, RUST-ENTITIES-7
- <https://www.sea-ql.org/SeaORM/docs/generate-entity/enumeration/>: RUST-ENTITIES-12
- <https://www.sea-ql.org/SeaORM/docs/relation/complex-relations/>: RUST-ENTITIES-11, RUST-ENTITIES-9
- <https://www.sea-ql.org/SeaORM/docs/relation/one-to-many/>: RUST-ENTITIES-10, RUST-ENTITIES-4
- <https://www.sea-ql.org/SeaORM/docs/relation/one-to-one/>: RUST-ENTITIES-4
- <https://xunit.net/docs/shared-context>: CSHARP-TESTING-DETERMINISTIC-NO-FLAKY-1, CSHARP-TESTING-XUNIT-CONSTRUCTOR-ISOLATION-1
