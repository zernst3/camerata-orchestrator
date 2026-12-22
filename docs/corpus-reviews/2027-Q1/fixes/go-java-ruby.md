# 2027-Q1: the Go, Ruby and Java rules, corrected

Areas `go`, `ruby` and `java` of #1221, on `park/corpus-fix-go-java-ruby`. Every source was opened by
the session that made the fix, on the day in the table. Where the page itself could not be reached
the publisher's released copy was opened instead and the source column names it. The class says why
the text was changed: FACT, the source shows that the rule was wrong or out of date or it reported
code the publisher calls correct. WORDING, the rule contradicted itself or its source in a detail.
The last column says what changes in a report:

1. correct code is no longer reported
2. a missed real problem is reported
3. nothing changes in what is reported

These rules have no check in code. A model reads their text, so the text is the check. Each rule with
a 1 or a 2 has two cases in `crates/rules/tests/fixtures/corrected_reporting/`: correct code that the
text has to allow in words and the unsafe code that it still has to name. All of them failed on the
old text. They do not prove what a model concludes, because no model was called.

`CORPUS_LOCK.toml` and the generated files are not in this branch.

## Fixed

### Wave 1: Go, 26 rules

15 change what is reported. Ordered by the number, then by how common the code is.

| Rule | Version | Before | After | Source | Opened | Class | Changes |
|---|---|---|---|---|---|---|---|
| GO-NO-GOROUTINE-GLOBALS-1 | 2 to 3 | Every mutable package-level variable was a fault, also one guarded by a mutex. | Only mutable package-level state without synchronization is a fault. A mutex, atomic operations or a channel make it correct. | https://go.dev/doc/articles/race_detector#Unprotected_global_variable (read in golang.org/x/website v0.0.0-20261221173523, the released copy of go.dev) | 2026-12-22 | FACT | 1 |
| GO-TESTING-DETERMINISTIC-NO-TIME-SLEEP-1 | 4 to 5 | Any time.Sleep or time.Now in a test was a fault and the title banned random seeds. | Only waiting on or reading the real clock is a fault. Inside a testing/synctest bubble (Go 1.25) both are fine. Random seeds are fixed, not banned. | https://pkg.go.dev/testing/synctest and https://go.dev/doc/go1.25 (released copy in golang.org/x/website v0.0.0-20261221173523) | 2026-12-22 | FACT | 1 |
| GO-GRPC-STATUS-CODES-CORRECT-1 | 4 to 5 | An expired deadline and an exhausted resource had to be Unavailable, which was called safe to retry. The title gave PERMISSION_DENIED for auth. | An expired deadline is DeadlineExceeded, an exhausted quota or resource is ResourceExhausted and a caller without valid credentials is Unauthenticated. Unavailable may be retried only when the call is idempotent. | https://pkg.go.dev/google.golang.org/grpc/codes (read in google.golang.org/grpc v1.86.0, codes/codes.go) | 2026-12-22 | FACT | 1 |
| GO-ERRORS-MUST-BE-CHECKED-1 | 4 to 5 | A naked return was named a fault, and so was a deferred Close on a file that is only read. errcheck was said to report `_`. | Discarded errors are the fault. A deferred Close on a file that was only read and a call such as fmt.Println need no check. errcheck reports `_` only with check-blank. | https://go.dev/doc/effective_go#defer and #named-results (released copy in golang.org/x/website v0.0.0-20261221173523), errcheck v1.30.0 README and errcheck/excludes.go, golangci-lint v2.16.0 .golangci.reference.yml | 2026-12-22 | FACT | 1 |
| GO-GORM-CONTEXT-QUERIES-1 | 3 to 4 | Every query had to be preceded by WithContext, so gorm.G[User](db).Find(ctx) and a tx inside db.WithContext(ctx).Transaction were faults. | Every query carries a context: through WithContext, as the argument of the finishing call in the generics API or through the transaction. | https://pkg.go.dev/gorm.io/gorm (read in gorm.io/gorm v1.31.2: generics.go, finisher_api.go, callbacks.go) | 2026-12-22 | FACT | 1 |
| GO-WEB-MIDDLEWARE-CROSS-CUTTING-1 | 4 to 5 | A handler that set a deadline with context.WithTimeout was a fault, which GO-WEB-HANDLER-TIMEOUTS-1 names as correct. | Repeated logging, auth and panic recovery are the fault. A handler may set a deadline for its own work. | https://go.dev/blog/context and its server example (released copy in golang.org/x/website v0.0.0-20261221173523), https://pkg.go.dev/net/http#Handler | 2026-12-22 | FACT | 1 |
| GO-ACCEPT-INTERFACES-RETURN-STRUCTS-1 | 2 to 3 | Every function had to return a concrete struct, also one written the way crc32.NewIEEE is. | A constructor returns the interface when the type exists only to implement it. Errors are returned as `error`. | https://go.dev/doc/effective_go#generality (released copy in golang.org/x/website v0.0.0-20261221173523) | 2026-12-22 | FACT | 1 |
| GO-ERROR-WRAPPING-WITH-FMT-W-1 | 2 to 3 | Every error with added context had to use %w, which was said to cost nothing. | %w is for errors that callers may need to inspect. An error that only exposes an implementation detail is formatted with %v on purpose. | https://go.dev/blog/go1.13-errors, section Whether to Wrap (released copy in golang.org/x/website v0.0.0-20261221173523) | 2026-12-22 | FACT | 1 |
| GO-GRPC-INTERCEPTORS-AUTH-LOGGING-1 | 4 to 5 | Tracing had to be an interceptor, which OpenTelemetry no longer ships. Turning a domain error into a status code in a handler was a fault. | Tracing may be a stats handler. A handler or a shared helper may map a domain error to a status code. Authentication and panic recovery written per handler stay a fault. | otelgrpc v0.73.0 stats_handler.go (go.opentelemetry.io/contrib, only NewServerHandler and NewClientHandler) and https://pkg.go.dev/google.golang.org/grpc#UnaryServerInterceptor | 2026-12-22 | FACT | 1 |
| GO-GRPC-STREAMING-CLEANUP-1 | 4 to 5 | The example returned nothing on any Recv error and named context.DeadlineExceeded as its error. A loop that relied on the error from Recv was a fault. | io.EOF is the normal end and returns nil, any other error is returned and carries codes.DeadlineExceeded or codes.Canceled. Going on after an error is the fault. | grpc examples route_guide/server/server.go (v0.0.0-20261217174503) and google.golang.org/grpc v1.86.0 stream.go | 2026-12-22 | FACT | 1 |
| GO-PACKAGE-BOUNDARIES-CLEAR-1 | 2 to 3 | Every module had to keep implementation details under internal/ and only the package root counted as public API. | Packages outside internal/ are the public API. A single package or a small command needs no internal/. Implementation packages that other modules should not use belong there. | https://go.dev/doc/modules/layout and https://go.dev/doc/go1.4#internalpackages (released copy in golang.org/x/website v0.0.0-20261221173523) | 2026-12-22 | FACT | 1 |
| GO-TESTING-COLOCATED-TEST-FILES-1 | 4 to 5 | Every source file foo.go needed a foo_test.go of the same name beside it. | The tests of a package live in its directory in files that end in _test.go. Matching names are a habit and not a requirement. | https://go.dev/doc/code#Testing (released copy in golang.org/x/website v0.0.0-20261221173523), https://pkg.go.dev/testing and https://pkg.go.dev/cmd/go#hdr-Test_packages | 2026-12-22 | FACT | 1 |
| GO-TESTING-HELPER-T-HELPER-1 | 4 to 5 | Any function that takes *testing.T needed t.Helper(), which covers each Test function and each closure given to t.Run. | Test functions and closures given to t.Run are no helpers. Every other function that takes *testing.T and may fail the test calls t.Helper() first. | https://pkg.go.dev/testing#T.Helper and thelper v0.7.1 pkg/analyzer/analyzer.go (leaves out subtest functions) | 2026-12-22 | FACT | 1 |
| GO-GORM-PARAMETERIZED-QUERIES-1 | 3 to 4 | db.Order was said to parameterize and escape its argument. gosec was said to cover GORM calls. | Only values bound to a placeholder are safe. A string given to Order, Select, Group, Having, Table, Joins or as an inline condition reaches the SQL as it is, so a column or sort direction from a request comes from a fixed list. | https://pkg.go.dev/gorm.io/gorm (read in gorm.io/gorm v1.31.2: chainable_api.go, statement.go) and gosec v2.31.0 rules/sql.go | 2026-12-22 | FACT | 2 |
| GO-WEB-REQUEST-BINDING-VALIDATION-1 | 4 to 5 | Constraints went in a `validate` tag in Gin and Echo. Gin ignores that tag and Echo checks nothing until c.Validate is called. | Constraints go in the `binding` tag in Gin and in the `validate` tag in Echo, where c.Validate with a registered Validator checks them. | gin v1.12.0 binding/default_validator.go and context.go, echo v4.16.6 and v5.5.0 bind.go and context.go (proxy.golang.org), https://pkg.go.dev/github.com/gin-gonic/gin | 2026-12-22 | FACT | 2 |

The other 11 change nothing in what is reported. They need only the gates of the library.

| Rule | Version | Before | After | Source | Opened | Class | Changes |
|---|---|---|---|---|---|---|---|
| GO-GORM-MIGRATIONS-MANAGED-1 | 4 to 5 | AutoMigrate was said only to add tables, columns and indexes. | AutoMigrate also alters existing columns to match the structs and never drops one. | https://pkg.go.dev/gorm.io/gorm/migrator (read in gorm.io/gorm v1.31.2: migrator/migrator.go, AutoMigrate and MigrateColumn) | 2026-12-22 | FACT | 3 |
| GO-GORM-NO-N-PLUS-ONE-1 | 3 to 4 | The fix told the reader to call Join(), which does not exist. | Preload or Joins load related data in a fixed number of queries. | https://pkg.go.dev/gorm.io/gorm#DB.Joins (read in gorm.io/gorm v1.31.2: chainable_api.go, callbacks/query.go) | 2026-12-22 | WORDING | 3 |
| GO-GRPC-PROTO-GENERATED-IMMUTABLE-1 | 4 to 5 | A helper method had to move into the .proto file, which has no place for one. | A helper method moves into a hand-written .go file of the same package. A field change goes into the .proto file. | https://pkg.go.dev/google.golang.org/protobuf (v1.36.12, cmd/protoc-gen-go writes "DO NOT EDIT") | 2026-12-22 | WORDING | 3 |
| GO-LOGGING-STRUCTURED-1 | 4 to 5 | Loose key and value pairs were shown for *zap.Logger, which takes typed fields. | The example is slog. zap uses typed fields or Infow on the sugared logger. | https://pkg.go.dev/go.uber.org/zap#Logger.Info and https://pkg.go.dev/log/slog | 2026-12-22 | WORDING | 3 |
| GO-SQL-PARAMETERIZED-1 | 4 to 5 | A "Bandit-equivalent" gate was said to cover ORM calls and rows.Scan. | gosec G201, G202 and G701 look at database/sql calls. ORM calls need a review. The examples pass a context. | gosec v2.31.0 RULES.md, rules/sql.go and analyzers/sqlinjection.go (proxy.golang.org) | 2026-12-22 | FACT | 3 |
| GO-TESTING-BLACK-BOX-PKG-TEST-1 | 3 to 4 | A comment was said to be enough for a white-box test. | The linter skips files named *_internal_test.go, so a white-box test goes there. | testpackage v1.1.2 README (proxy.golang.org) and https://pkg.go.dev/cmd/go#hdr-Test_packages | 2026-12-22 | WORDING | 3 |
| GO-TESTING-TABLE-DRIVEN-T-RUN-1 | 3 to 4 | t.Error had to be used in a subtest so that all cases run. | Inside t.Run a t.Fatal ends only its own subtest, so all cases run with either. | https://pkg.go.dev/testing#T.FailNow and https://go.dev/blog/subtests (released copy in golang.org/x/website v0.0.0-20261221173523) | 2026-12-22 | FACT | 3 |
| GO-TESTING-INTEGRATION-BUILD-TAGS-1 | 3 to 4 | The build tag was called the idiomatic Go mechanism, which no cited page says. | The build tag is a mechanism of the go tool. It stays our default. | https://pkg.go.dev/cmd/go#hdr-Build_constraints | 2026-12-22 | WORDING | 3 |
| GO-WEB-GRACEFUL-SHUTDOWN-1 | 3 to 4 | Shutdown was said to close the server by force when the deadline passes. | Shutdown only returns the error and leaves the connections open, so server.Close() ends them. | https://pkg.go.dev/net/http#Server.Shutdown | 2026-12-22 | FACT | 3 |
| GO-WEB-HANDLER-TIMEOUTS-1 | 4 to 5 | A hung handler was said to exhaust a goroutine pool. | net/http starts a goroutine for each connection. TimeoutHandler answers 503 and does not stop the handler. | https://pkg.go.dev/net/http#TimeoutHandler and https://pkg.go.dev/net/http#Server.Serve | 2026-12-22 | WORDING | 3 |
| GO-WEB-STRUCTURED-ERROR-RESPONSES-1 | 4 to 5 | Most frameworks were said to have no opinion and the members to be required. | Echo v5 ships a handler for RFC 9457. The members are standard and not required. | echo v5.5.0 rfc9457.go (proxy.golang.org) and https://learn.microsoft.com/en-us/dotnet/api/microsoft.aspnetcore.mvc.problemdetails | 2026-12-22 | FACT | 3 |

**End of wave 1 (Go).**

## Choices, not built

Each is the owner's decision. Nothing in this table is in the branch.

| Rule | Question | Recommendation | Why |
|---|---|---|---|
| GO-PACKAGE-BOUNDARIES-CLEAR-1 | Should the kind change from `defect` to `default_with_exceptions`? | Yes. | The Go module guide starts with a module that has no `internal/` directory. The text now says so, but a rule with a stated exception is no longer a plain defect. |
| GO-GRPC-INTERCEPTORS-AUTH-LOGGING-1 | Should the kind change from `defect` to `default_with_exceptions`? | Yes. | GO-WEB-MIDDLEWARE-CROSS-CUTTING-1 says the same for HTTP and has that kind. |

## Left out

| Rule | Why | What was found |
|---|---|---|
| GO-GOROUTINE-LEAKS-DEFER-CLEANUP-1 | In the table of #1666, so not touched. | `qualifies` names `file.Open`, which does not exist. The function is `os.Open`. Work that has to outlive the request should follow the exception in GO-CONTEXT-PROPAGATION-1, because this text reads as if there were none. |
| GO-HANDLER-SERVICE-REPOSITORY-1 | The two cited articles could not be opened, so the correction is not confirmed. | The second look of the review says that neither article argues for packages by domain. |
| GO-GORM-NO-N-PLUS-ONE-1, one sentence | https://gorm.io/docs/preload.html could not be opened and the released source does not state it. The other corrections of the rule are made. | The review wants to add that `Joins` loads only has-one and belongs-to associations. |
| GO-CONTEXT-PROPAGATION-1, GO-GORM-TRANSACTIONS-MULTI-WRITE-1, GO-GRPC-CONTEXT-DEADLINES-1, GO-SMALL-INTERFACES-1, GO-TESTING-MOCK-AT-INTERFACE-BOUNDARY-1 | The second look found them current. | Nothing to correct. |

## Built although the review called it a choice

- GO-ERROR-WRAPPING-WITH-FMT-W-1: the review called it a choice. It is built as a FACT, because the Go article on error wrapping says when not to wrap and the old text reported exactly that code.

## Addresses that could not be opened

The network of this session does not allow them. No change to it was asked for.

- Go: go.dev (its released copy was read in golang.org/x/website), gorm.io, grpc.io, google.aip.dev and www.rfc-editor.org.
