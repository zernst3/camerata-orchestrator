# Addresses that sweep 3 could not reach, Q1 2027

From the third sweep of issue #1221 on 2026-12-22: 46 addresses on 16 hosts. **None of them is called dead.** The
session's network settings refuse the host, so nothing is known about the page itself. For most rules a
released package of the same publisher was read instead and is named in the rule's record.

An address of owasp.org/Top10 is allowed itself but redirects to top10.owasp.org, which is the host to allow.

## Hosts to allow, most addresses first

| Host | Addresses | Rules |
|---|---|---|
| guides.rubyonrails.org | 11 | 12 |
| github.com | 10 | 6 |
| brakemanscanner.org | 4 | 3 |
| www.rubydoc.info | 4 | 3 |
| docs.rubocop.org | 2 | 4 |
| martinfowler.com | 2 | 2 |
| rspec.info | 2 | 3 |
| rubystyle.guide | 2 | 2 |
| www.fastruby.io | 2 | 2 |
| api.rubyonrails.org | 1 | 1 |
| evilmartians.com | 1 | 1 |
| go.dev | 1 | 1 |
| owasp.org | 1 | 1 |
| rspec.rubystyle.guide | 1 | 2 |
| www.betterspecs.org | 1 | 4 |
| www.codewithjason.com | 1 | 1 |

## Addresses and the rules that cite them

- <https://api.rubyonrails.org/classes/ActiveSupport/Concern.html>: RUBY-CONCERNS-JUDICIOUSLY-1
- <https://brakemanscanner.org/docs/warning_types/dangerous_eval/>: RUBY-AVOID-EVAL-SEND-1
- <https://brakemanscanner.org/docs/warning_types/dangerous_send/>: RUBY-AVOID-EVAL-SEND-1
- <https://brakemanscanner.org/docs/warning_types/mass_assignment/>: RUBY-RAILS-STRONG-PARAMS-1
- <https://brakemanscanner.org/docs/warning_types/sql_injection/>: RUBY-RAILS-NO-STRING-SQL-1
- <https://docs.rubocop.org/rubocop-rspec/latest/cops_rspec.html>: RUBY-TESTING-AAA-STRUCTURE-1, RUBY-TESTING-DESCRIBE-NAMING-1, RUBY-TESTING-DETERMINISTIC-NO-FLAKY-1
- <https://docs.rubocop.org/rubocop/cops_metrics.html#metricsmethodlength>: RUBY-SMALL-METHODS-1
- <https://evilmartians.com/chronicles/flaky-tests-be-gone-long-lasting-relief-chronic-ci-retry-irritation>: RUBY-TESTING-DETERMINISTIC-NO-FLAKY-1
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
- <https://martinfowler.com/articles/consumerDrivenContracts.html>: INTEGRATION-API-CONTRACT-1
- <https://martinfowler.com/bliki/MonolithFirst.html>: ARCH-MONOLITH-FIRST-1
- <https://owasp.org/Top10/A01_2021-Broken_Access_Control/>: INTEGRATION-AUTH-SEAM-1
- <https://rspec.info/features/3-12/rspec-mocks/verifying-doubles/>: RUBY-TESTING-MOCK-AT-BOUNDARY-1
- <https://rspec.info/features/6-0/rspec-rails/directory-structure/>: RUBY-TESTING-INTEGRATION-LOCATION-1, RUBY-TESTING-UNIT-FILE-LOCATION-1
- <https://rspec.rubystyle.guide/>: RUBY-TESTING-AAA-STRUCTURE-1, RUBY-TESTING-DESCRIBE-NAMING-1
- <https://rubystyle.guide/#magic-comments>: RUBY-FROZEN-STRING-LITERAL-1
- <https://rubystyle.guide/#short-methods>: RUBY-SMALL-METHODS-1
- <https://www.betterspecs.org/>: RUBY-TESTING-AAA-STRUCTURE-1, RUBY-TESTING-DESCRIBE-NAMING-1, RUBY-TESTING-FACTORIES-OVER-FIXTURES-1, RUBY-TESTING-MOCK-AT-BOUNDARY-1
- <https://www.codewithjason.com/difference-system-specs-feature-specs/>: RUBY-TESTING-INTEGRATION-LOCATION-1
- <https://www.fastruby.io/blog/rspec/debug/how-to-debug-non-deterministic-specs.html>: RUBY-TESTING-DETERMINISTIC-NO-FLAKY-1
- <https://www.fastruby.io/blog/testing/the-aaa-pattern-writing-robust-tests-for-any-project-with-confidence.html>: RUBY-TESTING-AAA-STRUCTURE-1
- <https://www.rubydoc.info/gems/rubocop-rspec/RuboCop/Cop/RSpec/ContextWording>: RUBY-TESTING-DESCRIBE-NAMING-1
- <https://www.rubydoc.info/gems/rubocop-rspec/RuboCop/Cop/RSpec/DescribeClass>: RUBY-TESTING-DESCRIBE-NAMING-1
- <https://www.rubydoc.info/gems/rubocop-rspec/RuboCop/Cop/RSpec/SpecFilePathFormat>: RUBY-TESTING-UNIT-FILE-LOCATION-1
- <https://www.rubydoc.info/gems/rubocop-rspec/RuboCop/Cop/RSpec/VerifiedDoubles>: RUBY-TESTING-MOCK-AT-BOUNDARY-1
