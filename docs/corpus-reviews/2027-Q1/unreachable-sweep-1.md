# Sources not reachable from here: sweep 1

Read on 2026-12-22. 41 addresses on 24 hosts were refused by the network settings of the session. They are cited by the rules named behind each address. A rule can still be CURRENT when another opened page settled it: the queue files show which pages were used.

## Hosts to allow

```
api.rubyonrails.org
cheatsheetseries.owasp.org
developer.mozilla.org
docs.rs
docs.ruby-lang.org
endoflife.date
eslint.org
flask.palletsprojects.com
github.com
guides.rubyonrails.org
handlebarsjs.com
jinja.palletsprojects.com
llvm.org
mozilla.github.io
nvd.nist.gov
owasp.org
postgrest.org
pugjs.org
react.dev
supabase.com
www.cisa.gov
www.cognitect.com
www.rfc-editor.org
www.w3.org
```

## Addresses and the rules that cite them

### api.rubyonrails.org

- https://api.rubyonrails.org/classes/ActionView/Helpers/OutputSafetyHelper.html: SEC-NO-UNSAFE-HTML-SINK-1
- https://api.rubyonrails.org/classes/String.html: SEC-NO-UNSAFE-HTML-SINK-1

### cheatsheetseries.owasp.org

- https://cheatsheetseries.owasp.org/cheatsheets/Cross-Site_Request_Forgery_Prevention_Cheat_Sheet.html: SEC-CSRF-SERVER-RENDERED-FORMS-1
- https://cheatsheetseries.owasp.org/cheatsheets/Cross_Site_Scripting_Prevention_Cheat_Sheet.html: SEC-NO-UNSAFE-HTML-SINK-1
- https://cheatsheetseries.owasp.org/cheatsheets/Cryptographic_Storage_Cheat_Sheet.html: SEC-NO-WEAK-TOKEN-RANDOMNESS-1
- https://cheatsheetseries.owasp.org/cheatsheets/Deserialization_Cheat_Sheet.html: SEC-NO-UNSAFE-DESERIALIZATION-1
- https://cheatsheetseries.owasp.org/cheatsheets/Logging_Cheat_Sheet.html: ARCH-OBSERVABILITY-CORRELATION-ID-1 ARCH-OBSERVABILITY-LOG-CONSISTENCY-1 ARCH-OBSERVABILITY-SILENT-FAILURE-1 SEC-NO-SENSITIVE-DATA-IN-LOGS-1
- https://cheatsheetseries.owasp.org/cheatsheets/Logging_Vocabulary_Cheat_Sheet.html: ARCH-OBSERVABILITY-LOG-CONSISTENCY-1 SEC-NO-SENSITIVE-DATA-IN-LOGS-1
- https://cheatsheetseries.owasp.org/cheatsheets/OS_Command_Injection_Defense_Cheat_Sheet.html: SEC-NO-COMMAND-INJECTION-1
- https://cheatsheetseries.owasp.org/cheatsheets/REST_Security_Cheat_Sheet.html: SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1
- https://cheatsheetseries.owasp.org/cheatsheets/SQL_Injection_Prevention_Cheat_Sheet.html: SEC-NO-RAW-SQL-CONCAT-1
- https://cheatsheetseries.owasp.org/cheatsheets/Secrets_Management_Cheat_Sheet.html: SEC-NO-HARDCODED-SECRETS-1 SEC-NO-SECRET-FILE-1
- https://cheatsheetseries.owasp.org/cheatsheets/Transport_Layer_Security_Cheat_Sheet.html: SEC-NO-DISABLED-TLS-1
- https://cheatsheetseries.owasp.org/cheatsheets/Unvalidated_Redirects_and_Forwards_Cheat_Sheet.html: SEC-NO-OPEN-REDIRECT-1

### developer.mozilla.org

- https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/CORS: SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1

### docs.rs

- https://docs.rs/tokio/latest/tokio/process/struct.Command.html#method.kill_on_drop: ARCH-RESOURCE-LIFECYCLE-1

### docs.ruby-lang.org

- https://docs.ruby-lang.org/en/master/ERB.html: SEC-NO-UNSAFE-HTML-SINK-1

### endoflife.date

- https://endoflife.date/: SEC-NO-END-OF-LIFE-RUNTIME-1

### eslint.org

- https://eslint.org/docs/latest/rules/max-lines: SPIRIT-FILE-SIZE-1

### flask.palletsprojects.com

- https://flask.palletsprojects.com/en/stable/templating/: SEC-NO-UNSAFE-HTML-SINK-1

### github.com

- https://github.com/handlebars-lang/handlebars.js/blob/master/spec/basic.js: SEC-NO-UNSAFE-HTML-SINK-1
- https://github.com/mde/ejs/blob/main/README.md: SEC-NO-UNSAFE-HTML-SINK-1

### guides.rubyonrails.org

- https://guides.rubyonrails.org/active_support_core_extensions.html: SEC-NO-UNSAFE-HTML-SINK-1

### handlebarsjs.com

- https://handlebarsjs.com/guide/expressions.html: SEC-NO-UNSAFE-HTML-SINK-1

### jinja.palletsprojects.com

- https://jinja.palletsprojects.com/en/stable/api/: SEC-NO-UNSAFE-HTML-SINK-1
- https://jinja.palletsprojects.com/en/stable/templates/: SEC-NO-UNSAFE-HTML-SINK-1

### llvm.org

- https://llvm.org/docs/DeveloperPolicy.html: PROC-REGRESSION-TEST-1

### mozilla.github.io

- https://mozilla.github.io/nunjucks/templating.html: SEC-NO-UNSAFE-HTML-SINK-1

### nvd.nist.gov

- https://nvd.nist.gov/developers/vulnerabilities: SEC-NO-KNOWN-VULNERABLE-RUNTIME-1

### owasp.org

- https://owasp.org/Top10/A06_2021-Vulnerable_and_Outdated_Components/: SEC-NO-END-OF-LIFE-RUNTIME-1 SEC-NO-KNOWN-VULNERABLE-RUNTIME-1
- https://owasp.org/www-community/vulnerabilities/Deserialization_of_untrusted_data: SEC-NO-UNSAFE-DESERIALIZATION-1

### postgrest.org

- https://postgrest.org/en/stable/references/api/tables_views.html#operators: SEC-NO-QUERY-GRAMMAR-INJECTION-1

### pugjs.org

- https://pugjs.org/language/code.html: SEC-NO-UNSAFE-HTML-SINK-1
- https://pugjs.org/language/interpolation.html: SEC-NO-UNSAFE-HTML-SINK-1

### react.dev

- https://react.dev/reference/react-dom/components/common#dangerously-setting-the-inner-html: SEC-NO-UNSAFE-HTML-SINK-1

### supabase.com

- https://supabase.com/docs/guides/api/api-keys: SEC-NO-VENDOR-TOKEN-1
- https://supabase.com/docs/guides/database/connecting-to-postgres: SEC-NO-VENDOR-TOKEN-1

### www.cisa.gov

- https://www.cisa.gov/known-exploited-vulnerabilities-catalog: SEC-NO-KNOWN-VULNERABLE-RUNTIME-1

### www.cognitect.com

- https://www.cognitect.com/blog/2011/11/15/documenting-architecture-decisions: SPIRIT-DOC-DECISIONS-1

### www.rfc-editor.org

- https://www.rfc-editor.org/rfc/rfc9110.html#section-17.9: ARCH-NO-SECRETS-IN-URL-1

### www.w3.org

- https://www.w3.org/TR/trace-context/: ARCH-OBSERVABILITY-CORRELATION-ID-1
