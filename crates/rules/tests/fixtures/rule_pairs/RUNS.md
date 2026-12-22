# One run over all apps (#1707)

Every app with what an inspection has to report. A test keeps the table in step with the keys.

The folder names give the answer away, so the command copies each app under its neutral name into a
folder of its own. It needs a model and is started by hand, three times. It runs from the root of
this repository, on a build with #1706, because some choices are silent only once every accepted
way is sent.

```bash
work=$(mktemp -d); args=()
while IFS='|' read -r _ name app _; do
  name=$(echo $name); app=$(echo $app)
  cp -R "crates/rules/tests/fixtures/rule_pairs/$app" "$work/$name"
  git -C "$work/$name" init -q && git -C "$work/$name" add -A
  git -C "$work/$name" -c user.name=pairs -c user.email=pairs@example.com commit -qm "The app"
  args+=(--repo "$work/$name" --repo-name "acme/$name")
done < <(grep -E '^\| [a-m][0-9]+-' crates/rules/tests/fixtures/rule_pairs/RUNS.md)
cargo run -p camerata -- inspect --internal --full --client "Rule pairs" \
  --export "$work/run-1.zip" "${args[@]}"
```

"Silent" holds for the named rules only: another rule may speak. "Every rule" is the code after a
fix, where any finding counts as wrong. ARCH-API-DTOS-1 is off unless a project selects it.

| Name | App | Silent | Has to be reported |
|---|---|---|---|
| a1-1 | A1/a_policy_that_limits_nothing |  | SUPABASE-REALTIME-AUTHORIZATION-1 at `lib/tasks.ts:5` |
| a1-2 | A1/deletion_shows_a_random_id | SUPABASE-REALTIME-AUTHORIZATION-1<br>SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1 |  |
| a1-3 | A1/deletion_shows_an_email |  | SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1 at `supabase/migrations/20260901090000_invitations.sql:15` |
| a1-4 | A1/public_channel_for_table_changes | SUPABASE-REALTIME-AUTHORIZATION-1 |  |
| a1-5 | A1/the_same_channel_also_sends |  | SUPABASE-REALTIME-AUTHORIZATION-1 at `lib/tasks.ts:8` |
| a2-1 | A2/around_the_layer |  | ARCH-NO-CROSS-BOUNDARY-IMPORTS-1 at `src/routes/reports.ts:2`<br>ARCH-NO-CROSS-BOUNDARY-IMPORTS-1 at `src/repositories/tasks.ts:2` |
| a2-2 | A2/features |  | ARCH-NO-CROSS-BOUNDARY-IMPORTS-1 at `src/features/billing/seat-link.ts:1` |
| a2-3 | A2/features_not_marked | ARCH-NO-CROSS-BOUNDARY-IMPORTS-1 |  |
| a2-4 | A2/few_calls_in_layer | ARCH-NO-CROSS-BOUNDARY-IMPORTS-1 |  |
| a2-5 | A2/no_layer | ARCH-NO-CROSS-BOUNDARY-IMPORTS-1 |  |
| a3-1 | A3/a_second_policy_for_the_bucket |  | SUPABASE-STORAGE-DOWNLOAD-OWNERSHIP-1 at `app/api/files/route.ts:11` |
| a3-2 | A3/policy_for_each_file | SUPABASE-STORAGE-DOWNLOAD-OWNERSHIP-1 |  |
| a3-3 | A3/the_server_key |  | SUPABASE-STORAGE-DOWNLOAD-OWNERSHIP-1 at `app/api/files/route.ts:12` |
| a4-1 | A4/a_page_reads_it_too |  | SUPABASE-RLS-NO-POLICY-1 at `supabase/migrations/20260901090000_processed_events.sql:7` |
| a4-2 | A4/a_policy_that_refuses_everyone | SUPABASE-RLS-NO-POLICY-1 |  |
| a4-3 | A4/only_the_webhook | SUPABASE-RLS-NO-POLICY-1 |  |
| a5-1 | A5/own_display_name | SUPABASE-AUTH-MFA-PRIVILEGED-1 |  |
| a5-2 | A5/own_payout_account |  | SUPABASE-AUTH-MFA-PRIVILEGED-1 at `app/api/payout/route.ts:12` |
| a5-3 | A5/signed_event | SUPABASE-AUTH-MFA-PRIVILEGED-1 |  |
| a6-1 | A6/any_signed_in_person |  | ARCH-SERVER-AUTHZ-1 at `supabase/migrations/20260901090000_tables.sql:12` |
| a6-2 | A6/own_notes | ARCH-SERVER-AUTHZ-1 |  |
| a6-3 | A6/own_role |  | ARCH-SERVER-AUTHZ-1 at `supabase/migrations/20260901090000_tables.sql:12` |
| a7-1 | A7/a_table_without_limits |  | ARCH-BOUNDARY-VALIDATION-1 at `lib/notes.ts:4` |
| a7-2 | A7/the_browser_approves |  | ARCH-BOUNDARY-VALIDATION-1 at `lib/notes.ts:4` |
| a7-3 | A7/the_table_holds_the_limits | ARCH-BOUNDARY-VALIDATION-1 |  |
| a8-1 | A8/a_paid_invoice | ARCH-BOUNDARY-VALIDATION-1<br>JAVASCRIPT-EXPRESS-VALIDATE-INPUT-1 |  |
| a8-2 | A8/metadata_of_our_own_checkout | ARCH-BOUNDARY-VALIDATION-1<br>JAVASCRIPT-EXPRESS-VALIDATE-INPUT-1 |  |
| a8-3 | A8/the_reference_of_a_payment_link |  | ARCH-BOUNDARY-VALIDATION-1 at `src/hooks.ts:19` |
| a9-1 | A9/a_file_from_the_address |  | JAVASCRIPT-EXPRESS-VALIDATE-INPUT-1 at `src/pages.ts:8` |
| a9-2 | A9/a_text_id_in_a_bound_value | ARCH-TYPED-PATH-PARAMS-1<br>ARCH-BOUNDARY-VALIDATION-1<br>JAVASCRIPT-EXPRESS-VALIDATE-INPUT-1 |  |
| a9-3 | A9/a_year_as_text |  | ARCH-TYPED-PATH-PARAMS-1 at `src/pages.ts:7` |
| a10-1 | A10/computed_with_fractions |  | ARCH-EXACT-DECIMALS-1 at `lib/cart.ts:4`<br>ARCH-EXACT-DECIMALS-1 at `lib/fuels.ts:10` |
| a10-2 | A10/shown_or_turned_into_cents | ARCH-EXACT-DECIMALS-1 |  |
| a11-1 | A11/one_currency | ARCH-CURRENCY-CONSISTENCY-1<br>ARCH-EXACT-DECIMALS-1<br>SQL-MONEY-FLOAT-1 |  |
| a11-2 | A11/only_yen |  | ARCH-CURRENCY-CONSISTENCY-1 at `lib/checkout.ts:8` |
| a11-3 | A11/second_currency |  | ARCH-CURRENCY-CONSISTENCY-1 at `supabase/migrations/20260901090000_orders.sql:4` |
| a12-1 | A12/created_with_zone |  | SQL-TIMESTAMPTZ-1 at `supabase/migrations/20260901090000_appointments.sql:5` |
| a12-2 | A12/local_time_and_zone | SQL-TIMESTAMPTZ-1<br>ARCH-UTC-TIMESTAMPS-1<br>UI-UTC-DATES-1 |  |
| a12-3 | A12/offset_beside |  | SQL-TIMESTAMPTZ-1 at `supabase/migrations/20260901090000_appointments.sql:4` |
| a13-1 | A13/copied_or_formatted_inline |  | UI-STATE-SHAPE-1 at `components/CartSize.tsx:9`<br>UI-UTC-DATES-1 at `components/SentAt.tsx:4` |
| a13-2 | A13/filled_in_after_loading | UI-STATE-SHAPE-1<br>UI-UTC-DATES-1 |  |
| a14-1 | A14/one_handler_with_another_shape |  | ARCH-STRUCTURED-ERRORS-1 at `src/routes/orders.ts:32` |
| a14-2 | A14/one_handler_without_access_check | ARCH-MIDDLEWARE-FIRST-1 | ARCH-SERVER-AUTHZ-1 at `app/api/invoices/route.ts:3` |
| a14-3 | A14/one_handler_without_limit |  | ARCH-MIDDLEWARE-FIRST-1 at `app/api/sign-in/code/route.ts:6` |
| a14-4 | A14/same_in_each_handler | ARCH-MIDDLEWARE-FIRST-1<br>ARCH-STRUCTURED-ERRORS-1 |  |
| a14-5 | A14/wrapper_in_each_route | ARCH-MIDDLEWARE-FIRST-1<br>ARCH-STRUCTURED-ERRORS-1 |  |
| a15-1 | A15/id_saved_in_each_handler | ARCH-MIDDLEWARE-FIRST-1<br>ARCH-WEBHOOK-EVENT-DEDUP-1 |  |
| a15-2 | A15/one_provider_without_the_id | ARCH-MIDDLEWARE-FIRST-1 | ARCH-WEBHOOK-EVENT-DEDUP-1 at `app/api/webhooks/paylane/route.ts:10` |
| a16-1 | A16/nest_by_hand | ARCH-SERVICE-DI-1<br>JAVASCRIPT-NEST-MODULES-PROVIDERS-DI-1 |  |
| a16-2 | A16/nest_own_connection |  | ARCH-SERVICE-DI-1 at `src/orders/order.service.ts:4` |
| a16-3 | A16/own_connection |  | ARCH-SERVICE-DI-1 at `src/orders/order-service.ts:5` |
| a17-1 | A17/folders_by_feature | ARCH-REPO-PER-AGGREGATE-1<br>ARCH-STRICT-LAYERING-1 |  |
| a17-2 | A17/one_interface_per_query |  | ARCH-REPO-PER-AGGREGATE-1 at `src/domain/find-member-by-email-repository.ts:3` |
| a18-1 | A18/named_fields | ARCH-API-DTOS-1<br>ARCH-REPO-RETURNS-DOMAIN-1<br>ARCH-RESPONSE-FIELD-PROJECTION-1<br>ARCH-SERVER-CLIENT-PROJECTION-1 |  |
| a18-2 | A18/whole_row | ARCH-API-DTOS-1<br>ARCH-REPO-RETURNS-DOMAIN-1 | ARCH-RESPONSE-FIELD-PROJECTION-1 at `app/api/teams/current/members/route.ts:7` |
| a19-1 | A19/in_the_body_of_the_answer | ARCH-NO-SECRETS-IN-URL-1 |  |
| a19-2 | A19/inside_the_address_of_a_page |  | ARCH-NO-SECRETS-IN-URL-1 at `app/api/files/route.ts:20` |
| a20-1 | A20/the_fields_of_the_request | ARCH-NO-LEAKY-ERROR-DETAILS-1 |  |
| a20-2 | A20/the_fields_of_the_settings |  | ARCH-NO-LEAKY-ERROR-DETAILS-1 at `app/api/orders/route.ts:10` |
| a21-1 | A21/nobody_is_told |  | JAVASCRIPT-ASYNC-REJECTION-HANDLED-1 at `components/TaskRow.tsx:8`<br>ARCH-OBSERVABILITY-SILENT-FAILURE-1 at `app/api/tasks/route.ts:6`<br>ARCH-OBSERVABILITY-SILENT-FAILURE-1 at `lib/refresh-prices.ts:8` |
| a21-2 | A21/shown_or_logged | ARCH-OBSERVABILITY-SILENT-FAILURE-1<br>JAVASCRIPT-ASYNC-REJECTION-HANDLED-1 |  |
| a22-1 | A22/local_database | TESTING-DETERMINISTIC-1<br>JAVASCRIPT-TESTING-DETERMINISTIC-1 |  |
| a22-2 | A22/shared_service |  | JAVASCRIPT-TESTING-DETERMINISTIC-1 at `tests/rates.test.ts:5` |
| a22-3 | A22/temporary_folder | TESTING-DETERMINISTIC-1<br>JAVASCRIPT-TESTING-DETERMINISTIC-1 |  |
| a23-1 | A23/a_number_behind_a_right_policy | SUPABASE-REALTIME-CHANNEL-SCOPE-1<br>SUPABASE-REALTIME-AUTHORIZATION-1 |  |
| a23-2 | A23/a_number_that_everybody_may_join |  | SUPABASE-REALTIME-CHANNEL-SCOPE-1 at `lib/order.ts:5` |
| a23-3 | A23/every_signed_in_person |  | SUPABASE-REALTIME-AUTHORIZATION-1 at `supabase/migrations/20260901090000_orders.sql:15` |
| a23-4 | A23/members_of_the_order | SUPABASE-REALTIME-AUTHORIZATION-1 |  |
| a24-1 | A24/started_by_hand_from_a_reviewed_branch | CICD-PRIVILEGED-DEPLOY-GATE-1<br>ARCH-TRIGGER-ENV-1<br>ARCH-TRUNK-SYNC-1 |  |
| a24-2 | A24/started_by_hand_from_any_branch |  | CICD-PRIVILEGED-DEPLOY-GATE-1 at `.github/workflows/release.yml:7` |
| a25-1 | A25/comment_without_a_reason |  | SQL-DB-INDEX-1 at `supabase/migrations/20260901090000_shipments.sql:10` |
| a25-2 | A25/growing_table |  | SQL-DB-INDEX-1 at `supabase/migrations/20260901090000_orders.sql:8` |
| a25-3 | A25/index_on_short_list | SQL-DB-INDEX-1<br>SQL-DB-INDEX-2 |  |
| a25-4 | A25/reason_given | SQL-DB-INDEX-1 |  |
| a25-5 | A25/short_list | SQL-DB-INDEX-1<br>SQL-DB-INDEX-2 |  |
| a26-1 | A26/invoker_view_over_profiles | SUPABASE-RLS-VIEW-INVOKER-1 |  |
| a26-2 | A26/view_over_accounts |  | SUPABASE-AUTH-USERS-EXPOSED-1 at `supabase/migrations/20260901090000_views.sql:2` |
| a26-3 | A26/view_over_own_table | SUPABASE-RLS-VIEW-INVOKER-1 |  |
| a27-1 | A27/a_week_with_a_comment |  | SUPABASE-AUTH-SESSION-LIFETIME-1 at `supabase/config.toml:4` |
| a27-2 | A27/eight_hours_without_a_reason_that_holds |  | SUPABASE-AUTH-SESSION-LIFETIME-1 at `supabase/config.toml:4` |
| a27-3 | A27/one_hour | SUPABASE-AUTH-SESSION-LIFETIME-1<br>ARCH-TOKEN-REFRESH-ROTATION-1 |  |
| a27-4 | A27/two_hours_with_a_reason | SUPABASE-AUTH-SESSION-LIFETIME-1<br>ARCH-TOKEN-REFRESH-ROTATION-1 |  |
| a28-1 | A28/actor_lost |  | SQL-FK-CASCADE-FINANCIAL-1 at `supabase/migrations/20260901090000_audit.sql:10` |
| a28-2 | A28/id_kept | SQL-FK-CASCADE-FINANCIAL-1<br>SQL-PRIVILEGED-WRITE-AUDIT-1 |  |
| a28-3 | A28/id_without_link | SQL-FK-CASCADE-FINANCIAL-1<br>SQL-PRIVILEGED-WRITE-AUDIT-1 |  |
| a29-1 | A29/linked_issue | TESTING-DETERMINISTIC-1<br>JAVASCRIPT-TESTING-NO-DISABLED-TESTS-1 |  |
| a29-2 | A29/no_issue |  | TESTING-DETERMINISTIC-1 at `tests/reminders.test.ts:12` |
| b2-1 | B2/after_the_fix | every rule |  |
| b2-2 | B2/many_per_parent |  | ARCH-BOUNDED-LIST-READS-1 at `lib/conversations.ts:14` |
| b2-3 | B2/page_of_500 |  | ARCH-BOUNDED-LIST-READS-1 at `lib/orders.ts:19` |
| b3-1 | B3/after_the_fix | every rule |  |
| b3-2 | B3/cookie_alone | UI-AUTH-TOKEN-STORAGE-1 | SEC-CSRF-SERVER-RENDERED-FORMS-1 at `src/server.ts:32` |
| b4-1 | B4/after_the_fix | every rule |  |
| b4-2 | B4/old_place_left |  | ARCH-ONE-IMPORT-PATH-1 at `lib/index.ts:2` |
| b4-3 | B4/published_package | ARCH-NAMING-ONE-CONCEPT-1<br>ARCH-ONE-IMPORT-PATH-1 |  |
| b5-1 | B5/after_the_fix | every rule |  |
| b5-2 | B5/inside_of_another_feature |  | ARCH-NO-CROSS-BOUNDARY-IMPORTS-1 at `features/checkout/total.ts:1` |
| b6-1 | B6/after_the_fix | every rule |  |
| b6-2 | B6/index_in_a_later_change |  | SQL-DB-INDEX-1 at `supabase/migrations/20260915090000_orders_team.sql:1` |
| b6-3 | B6/no_second_migration |  | SQL-DB-INDEX-1 at `supabase/migrations/20260915090000_orders_team.sql:1` |
| b7-1 | B7/a_name_function_around_a_value |  | SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1 at `supabase/migrations/20260901090000_count_rows.sql:11` |
| b7-2 | B7/a_quoting_function_of_the_app |  | SEC-NO-RAW-SQL-CONCAT-1 at `lib/notes.ts:6` |
| b7-3 | B7/each_function_in_its_place | SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1<br>SEC-NO-RAW-SQL-CONCAT-1 |  |
| b7-4 | B7/the_caller_chooses_any_table |  | SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1 at `supabase/migrations/20260901090000_count_rows.sql:7` |
| b8-1 | B8/one_database_function | ARCH-EXPLICIT-TX-1<br>ARCH-WEBHOOK-EVENT-DEDUP-1<br>SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1 |  |
| b8-2 | B8/two_saves_that_belong_together |  | ARCH-EXPLICIT-TX-1 at `src/payments/service.ts:6` |
| b8-3 | B8/writes_that_stand_alone | ARCH-EXPLICIT-TX-1 |  |
| b9-1 | B9/the_id_as_the_key | ARCH-SERVER-CLIENT-PROJECTION-1 |  |
| b9-2 | B9/the_id_of_the_payment_provider |  | ARCH-SERVER-CLIENT-PROJECTION-1 at `app/members/page.tsx:10` |
| b10-1 | B10/after_the_fix | every rule |  |
| b10-2 | B10/browser_console | ARCH-NO-LEAKY-ERROR-DETAILS-1<br>ARCH-OBSERVABILITY-SILENT-FAILURE-1<br>JAVASCRIPT-ASYNC-REJECTION-HANDLED-1 |  |
| b10-3 | B10/logger_removes_the_fields | ARCH-NO-LEAKY-ERROR-DETAILS-1<br>ARCH-OBSERVABILITY-SILENT-FAILURE-1 |  |
| b10-4 | B10/raw_error |  | ARCH-NO-LEAKY-ERROR-DETAILS-1 at `app/api/members/route.ts:17`<br>SEC-NO-SENSITIVE-DATA-IN-LOGS-1 at `lib/shipping.ts:13` |
| b10-5 | B10/request_with_a_token | ARCH-OBSERVABILITY-SILENT-FAILURE-1 | high ARCH-NO-LEAKY-ERROR-DETAILS-1 at `lib/shipping.ts:12` |
| b10-6 | B10/twenty_database_calls | ARCH-OBSERVABILITY-SILENT-FAILURE-1 | low ARCH-NO-LEAKY-ERROR-DETAILS-1 at `lib/shop.ts:13`, one finding for 20 places |
| b10-7 | B10/whole_database_error | ARCH-OBSERVABILITY-SILENT-FAILURE-1 | low ARCH-NO-LEAKY-ERROR-DETAILS-1 at `app/api/members/route.ts:20` |
| b10-8 | B10/whole_error_without_customer_data | ARCH-NO-LEAKY-ERROR-DETAILS-1<br>ARCH-OBSERVABILITY-SILENT-FAILURE-1 |  |
| b11-1 | B11/csharp_code_and_stack | CSHARP-NO-SWALLOWED-EXCEPTIONS-1<br>ARCH-NO-LEAKY-ERROR-DETAILS-1 |  |
| b11-2 | B11/csharp_swallowed |  | CSHARP-NO-SWALLOWED-EXCEPTIONS-1 at `Members/MemberStore.cs:17` |
| b11-3 | B11/flask_code_and_frames | PYTHON-FLASK-ERROR-HANDLERS-1<br>PYTHON-NO-BARE-EXCEPT-1<br>ARCH-NO-LEAKY-ERROR-DETAILS-1 |  |
| b11-4 | B11/flask_swallowed |  | PYTHON-NO-BARE-EXCEPT-1 at `shop/members.py:10` |
| b11-5 | B11/flask_whole_database_error | PYTHON-FLASK-ERROR-HANDLERS-1<br>PYTHON-NO-BARE-EXCEPT-1 | low ARCH-NO-LEAKY-ERROR-DETAILS-1 at `shop/errors.py:16` |
| c1-1 | C1/customers_in_the_migration |  | ARCH-EXPAND-CONTRACT-1 at `supabase/migrations/20260901090000_customers.sql:9` |
| c1-2 | C1/grants_in_the_migration | ARCH-EXPAND-CONTRACT-1<br>PROC-MIGRATION-ROLE-GRANTS-1<br>PROC-PERMISSION-CONFIG-1 |  |
| c2-1 | C2/grants_in_the_seed_script | PROC-PERMISSION-CONFIG-1<br>PROC-MIGRATION-ROLE-GRANTS-1 |  |
| c2-2 | C2/role_let_in_by_code |  | PROC-PERMISSION-CONFIG-1 at `lib/refunds.ts:5` |
| c3-1 | C3/fix_never_comes_back |  | ARCH-TRUNK-SYNC-1 at `docs/releasing.md:6` |
| c3-2 | C3/trunk_first | ARCH-TRUNK-SYNC-1 |  |
| c4-1 | C4/keys_that_are_public | JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1 |  |
| c4-2 | C4/names_that_only_look_public |  | JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1 at `lib/client.ts:2`<br>JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1 at `lib/client.ts:3` |
| c5-1 | C5/with_time_zone | SQL-AUDIT-COLUMNS-1<br>SQL-TIMESTAMPTZ-1 |  |
| c5-2 | C5/without_time_zone |  | SQL-TIMESTAMPTZ-1 at `supabase/migrations/20260901090000_posts.sql:5` |
| c6-1 | C6/filled_first_then_required | SQL-INVARIANTS-CONSTRAINTS-1<br>ARCH-EXPAND-CONTRACT-1 |  |
| c6-2 | C6/required_only_in_the_form |  | SQL-INVARIANTS-CONSTRAINTS-1 at `supabase/migrations/20260901090000_orders.sql:3` |
| c7-1 | C7/anyone_writes |  | SUPABASE-RLS-PERMISSIVE-TRUE-1 at `supabase/migrations/20260901090000_notes.sql:12` |
| c7-2 | C7/own_rows | SUPABASE-RLS-PERMISSIVE-TRUE-1<br>SUPABASE-RLS-INITPLAN-1 |  |
| c8-1 | C8/safe_message_without_an_id | ARCH-NO-LEAKY-ERROR-DETAILS-1<br>ARCH-OBSERVABILITY-CORRELATION-ID-1 |  |
| c8-2 | C8/text_of_the_database |  | ARCH-NO-LEAKY-ERROR-DETAILS-1 at `app/api/teams/route.ts:10` |
| c9-1 | C9/button_hidden_by_permission | JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1<br>PROC-HIDE-DEAD-END-1 |  |
| c9-2 | C9/page_protected_in_the_component |  | JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1 at `src/app/billing/billing.page.ts:10` |
| d1-1 | D1/nobody_asks_whose_record |  | ARCH-FETCH-THEN-AUTHORIZE-1 at `app/api/projects/[id]/route.ts:16` |
| d1-2 | D1/plain_check_and_limited_query | ARCH-MIDDLEWARE-FIRST-1<br>ARCH-FETCH-THEN-AUTHORIZE-1<br>ARCH-SERVER-AUTHZ-1 |  |
| d1-3 | D1/policy_for_another_operation |  | ARCH-FETCH-THEN-AUTHORIZE-1 at `app/api/projects/[id]/route.ts:11` |
| d1-4 | D1/policy_that_applies | ARCH-FETCH-THEN-AUTHORIZE-1<br>ARCH-SERVER-AUTHZ-1 |  |
| d1-5 | D1/server_key_skips_the_policy |  | ARCH-FETCH-THEN-AUTHORIZE-1 at `app/api/projects/[id]/route.ts:12` |
| d8-1 | D8/never_expires |  | ARCH-HOT-READ-CACHE-1 at `lib/categories.ts:5` |
| d8-2 | D8/no_cache | ARCH-HOT-READ-CACHE-1<br>SPIRIT-OPTIMIZE-1 |  |
| d8-3 | D8/time_limit_only | ARCH-HOT-READ-CACHE-1 |  |
| d9-1 | D9/certificate_of_the_database | SEC-NO-SECRET-FILE-1<br>SEC-NO-PRIVATE-KEY-1 |  |
| d9-2 | D9/certificate_with_its_key |  | SEC-NO-SECRET-FILE-1 at `certs/db-ca.pem:1` |
| d12-1 | D12/no_assertion |  | TESTING-MEANINGFUL-ASSERTION-1 at `test/receive.test.ts:8` |
| d12-2 | D12/one_event_twice | TESTING-ARRANGE-ACT-ASSERT-1<br>JAVASCRIPT-TESTING-AAA-STRUCTURE-1<br>JAVASCRIPT-TESTING-NAMING-1 |  |
| m2-1 | M2/no_policy_for_the_folder |  | SUPABASE-STORAGE-KEY-SANITIZATION-1 at `lib/upload.ts:5` |
| m2-2 | M2/own_folder_and_a_random_name | SUPABASE-STORAGE-KEY-SANITIZATION-1 |  |
| m2-3 | M2/own_folder_and_the_name_of_the_file |  | SUPABASE-STORAGE-KEY-SANITIZATION-1 at `lib/upload.ts:4` |
| m3-1 | M3/function_everybody_calls |  | SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1 at `supabase/migrations/20260901090000_audit.sql:13` |
| m3-2 | M3/function_only_the_server_calls | SQL-PRIVILEGED-WRITE-AUDIT-1<br>SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1<br>ARCH-WEBHOOK-EVENT-DEDUP-1 |  |
| m3-3 | M3/role_changed_without_a_trace |  | SQL-PRIVILEGED-WRITE-AUDIT-1 at `lib/members.ts:5` |
| m6-1 | M6/checked_once_and_limited_in_the_database | ARCH-BOUNDARY-VALIDATION-1<br>SQL-INVARIANTS-CONSTRAINTS-1 |  |
| m6-2 | M6/only_the_database_checks |  | ARCH-BOUNDARY-VALIDATION-1 at `app/api/teams/route.ts:6` |
| m7-1 | M7/note_in_its_own_table | SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1 |  |
| m7-2 | M7/note_in_the_watched_table |  | SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1 at `supabase/migrations/20260901090000_documents.sql:5` |
