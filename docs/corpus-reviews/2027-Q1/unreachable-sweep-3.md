# Addresses that sweep 3 could not reach, Q1 2027

From the third sweep of issue #1221 on 2026-12-22: 81 addresses on 29 hosts. **None of them is called dead.** The
session's network settings refuse the host, so nothing is known about the page itself. For most rules a
released package of the same publisher was read instead and is named in the rule's record.

An address of owasp.org/Top10 is allowed itself but redirects to top10.owasp.org, which is the host to allow.

## Hosts to allow, most addresses first

| Host | Addresses | Rules |
|---|---|---|
| guides.rubyonrails.org | 11 | 12 |
| github.com | 10 | 6 |
| docs.spring.io | 7 | 9 |
| pmd.github.io | 6 | 6 |
| brakemanscanner.org | 4 | 3 |
| spotbugs.readthedocs.io | 4 | 3 |
| www.rubydoc.info | 4 | 3 |
| checkstyle.org | 3 | 2 |
| find-sec-bugs.github.io | 3 | 2 |
| martinfowler.com | 3 | 3 |
| maven.apache.org | 3 | 2 |
| docs.junit.org | 2 | 4 |
| docs.rubocop.org | 2 | 4 |
| rspec.info | 2 | 3 |
| rubystyle.guide | 2 | 2 |
| www.fastruby.io | 2 | 2 |
| api.rubyonrails.org | 1 | 1 |
| assertj.github.io | 1 | 1 |
| docs.oracle.com | 1 | 1 |
| errorprone.info | 1 | 1 |
| evilmartians.com | 1 | 1 |
| go.dev | 1 | 1 |
| google.github.io | 1 | 1 |
| javadoc.io | 1 | 1 |
| owasp.org | 1 | 1 |
| rspec.rubystyle.guide | 1 | 2 |
| site.mockito.org | 1 | 1 |
| www.betterspecs.org | 1 | 4 |
| www.codewithjason.com | 1 | 1 |

## Addresses and the rules that cite them

- <https://api.rubyonrails.org/classes/ActiveSupport/Concern.html>: RUBY-CONCERNS-JUDICIOUSLY-1
- <https://assertj.github.io/doc/>: JAVA-TESTING-ASSERTIONS-ASSERTJ-1
- <https://brakemanscanner.org/docs/warning_types/dangerous_eval/>: RUBY-AVOID-EVAL-SEND-1
- <https://brakemanscanner.org/docs/warning_types/dangerous_send/>: RUBY-AVOID-EVAL-SEND-1
- <https://brakemanscanner.org/docs/warning_types/mass_assignment/>: RUBY-RAILS-STRONG-PARAMS-1
- <https://brakemanscanner.org/docs/warning_types/sql_injection/>: RUBY-RAILS-NO-STRING-SQL-1
- <https://checkstyle.org/checks/blocks/emptycatchblock.html>: JAVA-EXCEPTION-HANDLING-1
- <https://checkstyle.org/checks/design/finalclass.html>: JAVA-IMMUTABILITY-FINAL-1
- <https://checkstyle.org/checks/design/visibilitymodifier.html>: JAVA-IMMUTABILITY-FINAL-1
- <https://docs.junit.org/5.14.1/writing-tests/annotations.html>: JAVA-TESTING-AAA-STRUCTURE-1, JAVA-TESTING-DETERMINISTIC-1, JAVA-TESTING-INTEGRATION-TEST-LOCATION-1
- <https://docs.junit.org/6.0.2/writing-tests/display-names.html>: JAVA-TESTING-NAMING-1
- <https://docs.oracle.com/en/java/javase/21/docs/api/java.base/java/util/Optional.html>: JAVA-OPTIONAL-OVER-NULL-1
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
- <https://github.com/anthropics/anthropic-sdk-typescript>: AI-APP-NO-BROWSER-PROVIDER-CALLS-1
- <https://github.com/flyerhzm/bullet>: RUBY-RAILS-EAGER-LOAD-1
- <https://github.com/gitleaks/gitleaks>: RUBY-RAILS-NO-SECRETS-IN-CODE-1
- <https://github.com/google-gemini/deprecated-generative-ai-js/blob/main/src/gen-ai.ts>: AI-APP-NO-BROWSER-PROVIDER-CALLS-1
- <https://github.com/googleapis/js-genai>: AI-APP-NO-BROWSER-PROVIDER-CALLS-1
- <https://github.com/openai/openai-node>: AI-APP-NO-BROWSER-PROVIDER-CALLS-1
- <https://github.com/rspec/rspec-mocks>: RUBY-TESTING-MOCK-AT-BOUNDARY-1
- <https://github.com/rubocop/rubocop/blob/master/lib/rubocop/cop/style/frozen_string_literal_comment.rb>: RUBY-FROZEN-STRING-LITERAL-1
- <https://github.com/thoughtbot/factory_bot>: RUBY-TESTING-FACTORIES-OVER-FIXTURES-1
- <https://github.com/thoughtbot/factory_bot/blob/main/GETTING_STARTED.md>: RUBY-TESTING-FACTORIES-OVER-FIXTURES-1
- <https://go.dev/doc/articles/race_detector>: PROC-PR-CONCURRENCY-1
- <https://google.github.io/styleguide/javaguide.html#s6.2-caught-exceptions>: JAVA-EXCEPTION-HANDLING-1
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
- <https://martinfowler.com/articles/consumerDrivenContracts.html>: INTEGRATION-API-CONTRACT-1
- <https://martinfowler.com/articles/nonDeterminism.html>: JAVA-TESTING-DETERMINISTIC-1
- <https://martinfowler.com/bliki/MonolithFirst.html>: ARCH-MONOLITH-FIRST-1
- <https://maven.apache.org/guides/introduction/introduction-to-the-standard-directory-layout.html>: JAVA-TESTING-UNIT-TEST-LOCATION-1
- <https://maven.apache.org/surefire/maven-failsafe-plugin/examples/inclusion-exclusion.html>: JAVA-TESTING-INTEGRATION-TEST-LOCATION-1
- <https://maven.apache.org/surefire/maven-surefire-plugin/examples/inclusion-exclusion.html>: JAVA-TESTING-UNIT-TEST-LOCATION-1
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
- <https://site.mockito.org/javadoc/current/org/mockito/Mockito.html>: JAVA-TESTING-MOCK-BOUNDARIES-1
- <https://spotbugs.readthedocs.io/en/stable/bugDescriptions.html#de-method-might-ignore-exception-de-might-ignore>: JAVA-EXCEPTION-HANDLING-1
- <https://spotbugs.readthedocs.io/en/stable/bugDescriptions.html#iju-assert-method-invoked-from-run-method>: JAVA-TESTING-DETERMINISTIC-1
- <https://spotbugs.readthedocs.io/en/stable/bugDescriptions.html#odr-method-may-fail-to-close-database-resource-on-exception-odr-open-database-resource>: JAVA-RESOURCE-MANAGEMENT-1
- <https://spotbugs.readthedocs.io/en/stable/bugDescriptions.html#os-method-may-fail-to-close-stream-on-exception-os-open-stream>: JAVA-RESOURCE-MANAGEMENT-1
- <https://www.betterspecs.org/>: RUBY-TESTING-AAA-STRUCTURE-1, RUBY-TESTING-DESCRIBE-NAMING-1, RUBY-TESTING-FACTORIES-OVER-FIXTURES-1, RUBY-TESTING-MOCK-AT-BOUNDARY-1
- <https://www.codewithjason.com/difference-system-specs-feature-specs/>: RUBY-TESTING-INTEGRATION-LOCATION-1
- <https://www.fastruby.io/blog/rspec/debug/how-to-debug-non-deterministic-specs.html>: RUBY-TESTING-DETERMINISTIC-NO-FLAKY-1
- <https://www.fastruby.io/blog/testing/the-aaa-pattern-writing-robust-tests-for-any-project-with-confidence.html>: RUBY-TESTING-AAA-STRUCTURE-1
- <https://www.rubydoc.info/gems/rubocop-rspec/RuboCop/Cop/RSpec/ContextWording>: RUBY-TESTING-DESCRIBE-NAMING-1
- <https://www.rubydoc.info/gems/rubocop-rspec/RuboCop/Cop/RSpec/DescribeClass>: RUBY-TESTING-DESCRIBE-NAMING-1
- <https://www.rubydoc.info/gems/rubocop-rspec/RuboCop/Cop/RSpec/SpecFilePathFormat>: RUBY-TESTING-UNIT-FILE-LOCATION-1
- <https://www.rubydoc.info/gems/rubocop-rspec/RuboCop/Cop/RSpec/VerifiedDoubles>: RUBY-TESTING-MOCK-AT-BOUNDARY-1
