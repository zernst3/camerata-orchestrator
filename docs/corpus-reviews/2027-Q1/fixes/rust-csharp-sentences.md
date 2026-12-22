# Rust and C#: the changed sentences in full

Companion of `rust-csharp.md`. For each rule only the sentences that changed, old and then new, in the order of the waves. A sentence that stands in several fields is shown once.

## Wave 1

### CSHARP-ASPNETCORE-MODEL-VALIDATION-1

- `title`
  - was: [ApiController] automatic 400 responses are active; validation errors never reach business logic
  - now: API requests with invalid data get an automatic 400 through [ApiController] or AddValidation(); validation errors never reach business logic
- `decision.why`
  - was: Without this attribute, the action body runs with an invalid ModelState, and only a manual ModelState.IsValid check prevents malformed data from reaching business logic. The manual guard is a code smell in two directions: it repeats the same pattern in every controller that forgets the attribute, and its absence is invisible (the action simply proceeds with invalid data). [ApiController] makes the guard structural and unconditional: no route handler can receive an invalid model because the framework rejects it at the binding layer.
  - now: Minimal APIs get the same behavior from AddValidation() since ASP.NET Core 10. Without either, the action body runs with an invalid ModelState, and only a manual ModelState.IsValid check prevents malformed data from reaching business logic. The manual guard is a code smell in two directions: it repeats the same pattern in every controller that forgets the attribute, and its absence is invisible (the action simply proceeds with invalid data). [ApiController] makes the guard structural and unconditional: no action of such a controller can receive an invalid model because the framework rejects it at the binding layer.
- `option.apicontroller-auto-400.label`
  - was: [ApiController] on every controller; automatic 400 on invalid ModelState
  - now: [ApiController] on every API controller or AddValidation() for Minimal APIs; automatic 400 on invalid input
- `option.apicontroller-auto-400.directive`
  - was: Every controller class carries the [ApiController] attribute (or inherits from a base class that does). Request DTOs declare Data Annotation or FluentValidation constraints that express the valid input shape. Manual ModelState.IsValid guards inside action methods are forbidden: the attribute makes them redundant and their presence signals that [ApiController] is missing.
  - now: Every API controller carries the [ApiController] attribute (on the class, on a base class or on the assembly). Minimal APIs call AddValidation() (ASP.NET Core 10 and later) or run an endpoint filter that returns 400. Controllers and Razor Pages that return HTML check ModelState.IsValid themselves and show the form again; that check is correct there, and a handler that saves the input without it is a fault. An endpoint that calls DisableValidation() counts as not validated unless it checks the input in another way. Request DTOs declare Data Annotation constraints that express the valid input shape; a FluentValidation validator also counts when the app calls it or runs it in a filter. Manual ModelState.IsValid guards inside API action methods are forbidden: the attribute makes them redundant and their presence signals that [ApiController] is missing.
- `option.apicontroller-auto-400.remediation`
  - was: Add the [ApiController] attribute to the controller class (or its base class) and add Data Annotation or FluentValidation constraints to the request DTO describing valid input. Remove any manual ModelState.IsValid check from the action body, since the attribute now returns 400 automatically before the action runs.
  - now: Add the [ApiController] attribute to the controller class (or its base class) and add Data Annotation constraints to the request DTO describing valid input. For Minimal APIs on ASP.NET Core 10 or later, call builder.Services.AddValidation() instead. Remove any manual ModelState.IsValid check from the API action body, since the attribute now returns 400 automatically before the action runs.
- `option.apicontroller-auto-400.why`
  - was: [ApiController] enforces model validity structurally at the framework layer; no action body runs against an invalid model, and no per-action guard is needed.
  - now: [ApiController] enforces model validity structurally at the framework layer; no API action body runs against an invalid model, and no per-action guard is needed.
- `option.manual-modelstate-guards.directive`
  - was: Controllers do not carry [ApiController].
  - now: API controllers do not carry [ApiController] (controllers that return views are not meant here).
- `option.no-model-validation.directive`
  - was: Request parameters are accepted without Data Annotations or ModelState checks.
  - now: Request parameters are accepted without Data Annotations, ModelState checks, AddValidation() or a validation filter.
- `sources.url`
  - now: https://learn.microsoft.com/en-us/aspnet/core/mvc/models/validation?view=aspnetcore-10.0 https://learn.microsoft.com/en-us/aspnet/core/release-notes/aspnetcore-10.0?view=aspnetcore-10.0
- `sources.title`
  - now: Model validation in ASP.NET Core MVC and Razor Pages | Microsoft Learn What's new in ASP.NET Core 10: validation support in Minimal APIs | Microsoft Learn

### CSHARP-ASPNETCORE-AUTHORIZE-ATTRIBUTE-1

- `decision.why`
  - was: A forgotten [AllowAnonymous] produces a 401, which is visible immediately; a forgotten [Authorize] produces silent unauthorized access, which may go undetected until a security review or an incident.
  - now: A forgotten [AllowAnonymous] produces a 401 from an API or a login redirect from a web page, which is visible immediately; a forgotten [Authorize] produces silent unauthorized access, which may go undetected until a security review or an incident.
- `decision.why`
  - now: Microsoft names a fallback policy that requires an authenticated user as the preferred way to protect every endpoint at once.
- `option.authorize-at-controller-or-group-level.directive`
  - now: An app that sets a fallback policy requiring an authenticated user (SetFallbackPolicy or AuthorizationOptions.FallbackPolicy) already protects every endpoint without authorization metadata, so it meets this rule without a class-level [Authorize]. A default policy (SetDefaultPolicy) does not do that, because it applies only where [Authorize] or RequireAuthorization() stands. A fallback policy that lets anonymous users pass does not count either. Static files that are served before the authorization middleware stay public.
- `option.authorize-at-controller-or-group-level.remediation`
  - was: Add [Authorize] at the controller class level (or on the Minimal API route group via RequireAuthorization()) instead of relying on it being present, or absent, on individual actions.
  - now: Set a fallback policy that requires an authenticated user, or add [Authorize] at the controller class level (on a Minimal API route group, RequireAuthorization()), instead of relying on it being present, or absent, on individual actions.
- `option.authorize-at-controller-or-group-level.remediation`
  - was: Verify by removing all per-action [Authorize] attributes and confirming every endpoint in the controller still requires authentication except the ones explicitly marked [AllowAnonymous].
  - now: Keep every [Authorize] that names a role or a policy. Verify by sending an anonymous request to every endpoint and confirming only those marked [AllowAnonymous] answer it.
- `option.authorize-per-action.directive`
  - was: No [Authorize] appears at the controller class level.
  - now: No [Authorize] appears at the controller class level and the app sets no fallback policy that requires an authenticated user.
- `option.global-authorize-filter.label`
  - was: Global authorization filter applied to all routes via AddControllers options
  - now: Fallback policy (or a global authorization filter) that requires an authenticated user on every endpoint
- `option.global-authorize-filter.directive`
  - was: A global authorization filter is registered via builder.Services.AddControllers(options => options.Filters.Add(new AuthorizeFilter())), making all routes require authentication by default. [AllowAnonymous] is applied to intentionally public endpoints.
  - now: A fallback policy that requires an authenticated user is set with SetFallbackPolicy or AuthorizationOptions.FallbackPolicy, so every endpoint without authorization metadata requires sign-in. A global AuthorizeFilter added through AddControllers does the same for MVC only; it is the older form and Microsoft recommends replacing it with a policy. [AllowAnonymous] is applied to intentionally public endpoints.
- `option.global-authorize-filter.why`
  - was: Achieves the same opt-out guarantee as class-level [Authorize] but via infrastructure rather than attribute convention; requires documenting the global filter clearly so developers understand why unattributed actions are not public.
  - now: Achieves the same opt-out guarantee as class-level [Authorize] but via infrastructure rather than attribute convention; requires documenting the fallback policy clearly so developers understand why unattributed actions are not public.
- `sources.url`
  - now: https://learn.microsoft.com/en-us/aspnet/core/security/authorization/policies?view=aspnetcore-10.0
- `sources.title`
  - now: Policy-based authorization in ASP.NET Core: default and fallback policies | Microsoft Learn

### CSHARP-ASPNETCORE-MIDDLEWARE-ORDERING-1

- `decision.why`
  - was: Reversing them means authorization runs with no principal and every policy check either fails open or throws.
  - now: Reversing them means authorization runs before the user is identified, so a signed-in user is treated as anonymous.
- `decision.why`
  - was: Exception handling middleware (UseExceptionHandler / UseDeveloperExceptionPage) must appear first so it can catch exceptions from every layer beneath it, including auth; placed anywhere else it misses whatever is above it.
  - now: Exception handling middleware (UseExceptionHandler / UseDeveloperExceptionPage) must appear early so it can catch exceptions from every layer beneath it, including auth; placed anywhere else it misses whatever is above it.
- `option.canonical-middleware-order.directive`
  - was: Middleware is registered in this order: UseExceptionHandler (or UseDeveloperExceptionPage in development) first, then UseHsts, UseHttpsRedirection, UseStaticFiles, UseRouting, UseCors, UseAuthentication, UseAuthorization and finally MapControllers / MapEndpoints (or the equivalent endpoint registration).
  - now: The middleware the app registers itself follows this order. WebApplication adds UseRouting, UseAuthentication and UseAuthorization on its own when the app registers the services and does not call them, so a missing call to one of them is not a fault. The order: UseExceptionHandler (or UseDeveloperExceptionPage in development) first, then UseHsts, UseHttpsRedirection, UseStaticFiles, UseRouting, UseCors, UseAuthentication, UseAuthorization and finally the Map calls such as MapControllers, MapStaticAssets and MapGet.
- `option.canonical-middleware-order.directive`
  - was: No authorization middleware is registered before UseRouting.
  - now: UseAuthorization is not called before an explicit call to UseRouting, unless it is meant to apply only the fallback policy. UseAntiforgery comes after UseAuthentication and UseAuthorization. Another position is fine where the documentation of that middleware allows it: forwarded headers may run before the exception handler, static files may come before or after CORS (served before UseAuthorization they are public), and response caching and compression may stand in either order to each other.
- `option.canonical-middleware-order.remediation`
  - now: Leave out calls that WebApplication already makes.
- `option.canonical-middleware-order.why`
  - was: Each middleware requires specific context established by the middleware above it; the canonical order is the only order where all inter-middleware dependencies are satisfied.
  - now: Each middleware requires specific context established by the middleware above it; the canonical order satisfies all of these dependencies, and another order is valid only where the documentation of that middleware allows it.

### CSHARP-EFCORE-DBCONTEXT-SCOPED-1

- `decision.why`
  - was: Scoped (one instance per HTTP request, the AddDbContext<T> default) is the correct lifetime: the same instance flows through all injections within one request, enabling transactions that span multiple service calls, and is disposed at request end, releasing the database connection back to the pool.
  - now: Microsoft documents transient for code that runs operations in parallel and a factory for code that needs several units of work. Scoped (one instance per HTTP request, the AddDbContext<T> default) is the right lifetime for the rest: the same instance flows through all injections within one request, enabling transactions that span multiple service calls, and is disposed at request end, releasing the database connection back to the pool.
- `option.scoped-per-request.label`
  - was: DbContext registered as Scoped via AddDbContext<T>
  - now: DbContext registered as Scoped via AddDbContext<T>, or created through IDbContextFactory<T>
- `option.scoped-per-request.directive`
  - was: No AddSingleton<AppDbContext> or AddTransient<AppDbContext> call appears. IDbContextFactory<T> (which is registered as Singleton and creates Scoped or Transient contexts on demand) may be used for background services and Blazor Server components that have non-request lifetimes, but never as a replacement for direct Scoped injection in HTTP request handlers.
  - now: No AddSingleton<AppDbContext> call appears. IDbContextFactory<T> creates contexts that the calling code disposes; it is used for background services, Blazor Server components and any request handler or controller that needs more than one unit of work. A transient registration is used only to give operations that run in parallel a context each.
- `option.scoped-per-request.remediation`
  - was: Change the DbContext registration from AddSingleton or AddTransient to AddDbContext for the context type, which registers it as Scoped (per-request) by default.
  - now: Change the DbContext registration from AddSingleton, or from a transient registration whose services share work, to AddDbContext for the context type, which registers it as Scoped (per-request) by default.
- `option.transient-dbcontext.label`
  - was: DbContext registered as Transient
  - now: DbContext registered as Transient while services of one request share work through it
- `option.transient-dbcontext.directive`
  - was: DbContext is registered via AddTransient<AppDbContext>(), creating a new instance per injection site within a request.
  - now: DbContext is registered as transient although services in one request share work through it, so each injection site gets its own instance. A transient registration that gives parallel operations their own context is documented and not meant here.
- `option.transient-dbcontext.why`
  - was: Inappropriate for any scenario that requires cross-service transactionality within a request.
  - now: Whatever needs both writes to succeed or fail together breaks.

### CSHARP-EFCORE-ASNOTRACKING-1

- `decision.why`
  - was: For a query whose result is only being read (returned as a DTO, rendered in a view, written to a response), this tracking overhead is pure waste: a snapshot is allocated and never used, and the change tracker grows with every entity returned.
  - now: For a query whose result is only being read (entities rendered in a view or written to a response), this tracking overhead is pure waste: a snapshot is allocated and never used, and the change tracker grows with every entity returned.
- `decision.why`
  - was: AsNoTracking() opts out of this: returned entities are not attached to the change tracker, allocation is lower, query execution is faster (no snapshot construction), and the DbContext consumes less memory per request.
  - now: AsNoTracking() opts out of this: returned entities are not attached to the change tracker, allocation is lower, query execution is usually faster (no snapshot construction), and the DbContext consumes less memory per request. A query that projects into a DTO with no entity instance in it is never tracked and needs no call.
- `option.asnotracking-for-read-only.label`
  - was: AsNoTracking on all read-only queries; tracked queries only when SaveChanges follows
  - now: AsNoTracking on read-only queries that return entities; tracked queries only when SaveChanges follows
- `option.asnotracking-for-read-only.directive`
  - was: Every LINQ query whose result is not subsequently passed to SaveChanges calls .AsNoTracking() before execution.
  - now: Every LINQ query that returns entity instances which are only read calls .AsNoTracking() (or AsNoTrackingWithIdentityResolution() when the same entity appears many times in the result), unless the context sets NoTracking as its default. A Select projection whose result contains no entity instance needs no call, because EF Core does not track it.
- `option.asnotracking-for-read-only.directive`
  - was: The global default tracking behavior is not changed (AsNoTrackingWithIdentityResolution is not set globally) so that tracked queries remain the intentional opt-in for write paths.
  - now: Where the context sets NoTracking as its default, write paths call AsTracking().
- `option.asnotracking-for-read-only.why`
  - was: Read-only queries gain lower memory use, faster execution and smaller DbContext state; tracked queries remain available for the write path that needs them.
  - now: Read-only queries usually gain lower memory use, faster execution and smaller DbContext state; tracked queries remain available for the write path that needs them.
- `option.always-track.directive`
  - was: No AsNoTracking calls appear.
  - now: Queries that return entity instances only for reading have no AsNoTracking call and the context does not set NoTracking as its default.

### CSHARP-EFCORE-EXPLICIT-TRANSACTIONS-1

- `option.explicit-transaction-for-multi-write.directive`
  - was: Any service method that calls SaveChangesAsync more than once within a single logical operation wraps both calls in using var tx = await context.Database.BeginTransactionAsync(); ... await tx.CommitAsync() (with the full async/await pattern for rollback on exception).
  - now: Any service method that calls SaveChangesAsync more than once within a single logical operation wraps the calls in await using var tx = await context.Database.BeginTransactionAsync(); ... await tx.CommitAsync(). Disposing the transaction without a commit rolls it back. With a retrying execution strategy (EnableRetryOnFailure) the whole block runs inside context.Database.CreateExecutionStrategy().ExecuteAsync(...), because BeginTransactionAsync throws otherwise. A DbTransaction shared through UseTransactionAsync or a TransactionScope around the calls does the same job. With async calls the scope needs TransactionScopeAsyncFlowOption.Enabled. ExecuteUpdate and ExecuteDelete start no transaction of their own, so each counts as a write next to SaveChangesAsync.
- `option.explicit-transaction-for-multi-write.remediation`
  - was: Wrap the multiple SaveChangesAsync calls in this logical operation in an explicit transaction (using var tx = await context.Database.BeginTransactionAsync(); ... await tx.CommitAsync()), with rollback on exception.
  - now: Wrap the multiple SaveChangesAsync calls in this logical operation in an explicit transaction (await using var tx = await context.Database.BeginTransactionAsync(); ... await tx.CommitAsync()), which rolls back when it is disposed without a commit. If the context uses EnableRetryOnFailure, run the whole block inside context.Database.CreateExecutionStrategy().ExecuteAsync(...), or BeginTransactionAsync throws.
- `option.multiple-saveschanges-no-transaction.directive`
  - was: Service methods call SaveChangesAsync multiple times within a logical operation without wrapping them in an explicit transaction.
  - now: Service methods call SaveChangesAsync multiple times within a logical operation without an explicit transaction, a shared DbTransaction or a TransactionScope around them.
- `sources.url`
  - now: https://learn.microsoft.com/en-us/ef/core/miscellaneous/connection-resiliency
- `sources.title`
  - now: Connection Resiliency: EF Core (execution strategies and transactions) | Microsoft Learn

### CSHARP-SQL-PARAMETERIZED-1

- `qualifies`
  - was: Enforced by static analysis (Roslyn analyzers, Semgrep) that detect string concatenation or string interpolation in SQL queries flowing to execution.
  - now: Enforced by static analysis (Roslyn analyzers, Semgrep) that detect string concatenation or string interpolation in SQL strings flowing to execution, apart from the EF Core methods that turn an interpolated string into parameters.
- `decision.why`
  - was: String concatenation or string interpolation ($ strings) flowing into SqlCommand.ExecuteReader or LINQ query context are the failure modes to detect.
  - now: String concatenation or string interpolation ($ strings) that builds SqlCommand.CommandText or the argument of an EF Core Raw method is the failure mode. An interpolated string handed straight to FromSql, ExecuteSql or SqlQuery is not, because EF Core receives the values apart from the SQL text and binds each one as a parameter.
- `option.parameterized-queries.label`
  - was: use SqlParameter or Entity Framework parameter syntax
  - now: use SqlParameter, LINQ or the EF Core methods that parameterize an interpolated string
- `option.parameterized-queries.directive`
  - was: String concatenation, string interpolation or string.Format() are forbidden anywhere a value flows into query execution.
  - now: String concatenation, string interpolation or string.Format() are forbidden where the result is a plain string that is executed: SqlCommand and CommandText, FromSqlRaw, ExecuteSqlRaw and SqlQueryRaw. An interpolated string passed directly to EF Core's FromSql, FromSqlInterpolated, ExecuteSql, ExecuteSqlInterpolated or SqlQuery is safe, because EF Core turns each value into a parameter. That holds only when the `$` string with its values is written in the call itself, not for text that was built earlier.
- `option.parameterized-queries.remediation`
  - was: Replace the string-concatenated or interpolated SQL with a parameterized query, passing the dynamic value as a SqlParameter or through EF Core's parameterized LINQ syntax.
  - now: Replace the string-concatenated or interpolated SQL with a parameterized query, passing the dynamic value as a SqlParameter, through EF Core's parameterized LINQ syntax or as an interpolated string directly in FromSql, ExecuteSql or SqlQuery.
- `sources.url`
  - now: https://learn.microsoft.com/en-us/ef/core/querying/sql-queries
- `sources.title`
  - now: SQL Queries: EF Core (FromSql, ExecuteSql and SqlQuery pass each value as a parameter) | Microsoft Learn

### CSHARP-DEPENDENCY-INJECTION-CONSTRUCTOR-1

- `decision.why`
  - was: Constructor injection also makes circular dependencies obvious at compile time (circular constructor parameters cause compiler errors) rather than hidden at runtime.
  - now: A long constructor also shows that a class may have too many responsibilities.
- `decision.why`
  - was: C# 12's primary constructor syntax (public class OrderService(IOrderRepository repository, IEmailSender emailSender) : IOrderService { ... }) is an accepted, more concise way to express the same constructor-injection pattern; the captured parameters behave like private readonly fields as long as they are referenced somewhere in the class body. The one documented exception is Blazor: a razor component's constructor runs before the framework has a chance to supply parameters and cascading values the way a normal DI-resolved class does, so Blazor's own component model uses [Inject] property injection ([Inject] public IMyService MyService { get; set; } or the @inject directive) as its idiomatic mechanism, not a deprecated one. That carve-out is scoped to Component/@code blocks, not to ordinary services, handlers, or any other class the DI container constructs directly.
  - now: C# 12's primary constructor syntax (public class OrderService(IOrderRepository repository, IEmailSender emailSender) : IOrderService { ... }) is an accepted, more concise way to express the same constructor-injection pattern; the captured parameters can be reassigned inside the class, so assign them to a private readonly field where that matters. Blazor is a documented exception: since .NET 9 a component may take services through its constructor, and it may also use [Inject] property injection ([Inject] public IMyService MyService { get; set; } or the @inject directive) A second exception is code that creates its own scope with IServiceScopeFactory, which has to resolve the scoped services from that scope. The Blazor carve-out is scoped to Component/@code blocks, not to ordinary services, handlers, or any other class the DI container constructs directly.
- `option.constructor-injection.directive`
  - was: No [Inject] or [Service] attributes on properties or fields, EXCEPT inside a Blazor @code block / component class, where [Inject] property injection is the framework's own idiomatic mechanism and is not a violation of this rule.
  - now: No [Inject] or [Service] attributes on properties or fields, EXCEPT inside a Blazor @code block / component class, where Blazor supports [Inject] property injection next to constructor injection. Resolving from IServiceProvider is no violation in Program.cs, in registration factories and in code that creates its own scope with IServiceScopeFactory, in a hosted service or in work that outlives the request.
- `option.constructor-injection.why`
  - was: Constructor injection (traditional or primary-constructor form) is explicit, immutable, testable and makes circular dependencies obvious; Blazor components are the one place the framework itself requires property injection instead.
  - now: Constructor injection (traditional or primary-constructor form) is explicit, immutable, testable and shows when a class has too many dependencies; Blazor components may use constructor injection or property injection.
- `option.service-locator.directive`
  - was: Dependencies are resolved on-demand from IServiceProvider.GetRequiredService<T>() within the method or constructor.
  - now: A class that could take a dependency in its constructor resolves it from IServiceProvider.GetRequiredService<T>() in a method or constructor. Not part of this option: Program.cs, registration factories and code that creates its own scope with IServiceScopeFactory because it runs outside a request or outlives it.
- `sources.url`
  - now: https://learn.microsoft.com/en-us/aspnet/core/blazor/fundamentals/dependency-injection?view=aspnetcore-10.0 https://learn.microsoft.com/en-us/aspnet/core/fundamentals/host/hosted-services?view=aspnetcore-10.0
- `sources.title`
  - now: ASP.NET Core Blazor dependency injection (constructor injection and property injection) | Microsoft Learn Background tasks with hosted services in ASP.NET Core (a scope with GetRequiredService) | Microsoft Learn

### CSHARP-NO-HARDCODED-SECRETS-1

- `sources.url`
  - was: https://rules.sonarsource.com/csharp/RSPEC-2068/
  - now: https://learn.microsoft.com/en-us/aspnet/core/security/?view=aspnetcore-10.0
- `sources.url`
  - was: https://rules.sonarsource.com/csharp/rspec-2068/
  - now: https://www.nuget.org/packages/SonarAnalyzer.CSharp
- `sources.title`
  - was: SonarSource: C# Rule S2068: Hard-coded credentials are security-sensitive
  - now: ASP.NET Core security topics (managed identities, no secrets in configuration files) | Microsoft Learn
- `sources.title`
  - was: SonarC# S2068: Hard-coded credentials are security-sensitive
  - now: SonarAnalyzer.CSharp: the publisher's package that holds rule S2068 (hard-coded credentials)
- `decision.why`
  - was: The solution is to source all secrets from external configuration at runtime: environment variables (for .NET Core), Azure Key Vault (Azure-hosted apps), AWS Secrets Manager or a secrets management service.
  - now: The solution is to source all secrets from external configuration at runtime: the Secret Manager tool or environment variables in development, a managed identity (which needs no secret at all), Azure Key Vault, AWS Secrets Manager or another secrets management service in production.
- `option.external-config.label`
  - was: load all secrets from environment variables or Key Vault at runtime
  - now: load all secrets from outside the source at runtime
- `option.external-config.directive`
  - was: Secrets are loaded at runtime from: (1) environment variables in development and testing; (2) Azure Key Vault (or AWS Secrets Manager) in production.
  - now: Secrets are loaded at runtime from: (1) the Secret Manager tool (dotnet user-secrets) or environment variables in development and testing; (2) a managed identity where the service supports one, else Azure Key Vault (or AWS Secrets Manager) in production. An environment variable that the host sets in production also keeps the secret out of the source, but it is stored as plain text.
- `option.external-config.directive`
  - was: Appsettings.json contains placeholder values only (e.g., `"ConnectionString": "<keyvault-reference>"`) and is gitignored if it contains real values.
  - now: Appsettings.json contains placeholder values only (e.g., `"ConnectionString": "<keyvault-reference>"`) and never holds a real secret, even when it is gitignored. A clear placeholder in a comment or a template is no fault, unless a running system accepts it as the password.
- `option.external-config.remediation`
  - was: Remove the hardcoded secret from the source file and load it instead from an environment variable in development or Azure Key Vault (or AWS Secrets Manager) in production, injected via IConfiguration or the Options pattern.
  - now: Remove the hardcoded secret from the source file and load it instead from the Secret Manager tool in development or Azure Key Vault (or AWS Secrets Manager) in production, injected via IConfiguration or the Options pattern.
- `option.hardcoded-in-comments.label`
  - was: hardcode example secrets only in comments or config templates
  - now: keep a working secret in a comment or a config template
- `option.hardcoded-in-comments.directive`
  - was: Real secrets are never hardcoded, but example or dummy secrets (e.g., `password123` or `FAKE_API_KEY_DO_NOT_USE`) are placed in comments or example config files for documentation.
  - now: A secret that works against a real system is placed in a comment, an example config file or an appsettings.json file, gitignored or not. A clear placeholder such as `<keyvault-reference>` or `FAKE_API_KEY_DO_NOT_USE` is not part of this option.
- `option.hardcoded-in-comments.why`
  - was: A developer who copies the example without thinking ships a real-looking secret. Configuration templating with placeholders avoids that.
  - now: A working secret in a comment or a settings file is as readable as one in code, and one forced commit or shared folder is enough to leak it. A placeholder avoids that.

### CSHARP-NO-SWALLOWED-EXCEPTIONS-1

- `qualifies`
  - was: (CA1068 is an unrelated rule about CancellationToken parameter ordering and is not cited as enforcement here.) Conformance holds when these rules run in CI and swallowed exceptions fail the build.
  - now: (CA1068 is an unrelated rule about CancellationToken parameter ordering and is not cited as enforcement here.) CA1031 is off by default in .NET 10 and .NET 11, so the project has to turn it on. Conformance holds when these rules run in CI and swallowed exceptions fail the build.
- `title`
  - was: Exceptions are never silently swallowed; catch blocks log, rethrow or transform exceptions; no empty catch bodies
  - now: Exceptions are never silently swallowed; catch blocks log, rethrow or transform exceptions; no unexplained empty catch bodies
- `sources.url`
  - was: https://rules.sonarsource.com/csharp/RSPEC-2486/
  - now: https://www.nuget.org/packages/SonarAnalyzer.CSharp https://learn.microsoft.com/en-us/dotnet/core/extensions/queue-service
- `sources.title`
  - was: SonarSource: C# Rule S2486: Generic exceptions should not be ignored
  - now: SonarAnalyzer.CSharp: the publisher's package that holds rules S108 and S2486 Create a Queue Service: .NET (catches OperationCanceledException with a comment, logs every other exception in the loop) | Microsoft Learn
- `option.catch-specific-log-or-rethrow.directive`
  - was: Empty catch bodies are forbidden. Catch-all blocks (Exception) are allowed only at top-level application boundaries (request handlers, Main entry point) where they log and transform the error into a structured response.
  - now: Empty catch bodies are forbidden, except for an OperationCanceledException after a requested cancellation, with a comment that says so. Catch-all blocks (Exception) are allowed only at top-level application boundaries (request handlers, the loop of a background service, Main entry point) where they log the error and, in a request handler, transform it into a structured response.
- `option.catch-specific-log-or-rethrow.remediation`
  - was: Remove any empty catch body.
  - now: Remove any empty catch body, apart from one for OperationCanceledException that ends a canceled wait and says so in a comment.
- `option.catch-all-ignore.directive`
  - now: A catch of OperationCanceledException that ends a canceled wait and says so in a comment is not part of this option.

### CSHARP-IDISPOSABLE-USING-1

- `qualifies`
  - was: CA1001 (Types that own disposable fields should be disposable) is a related but distinct rule about a type's own Dispose implementation, not about wrapping local IDisposable usage in using; it does not conflict with a blanket 'no manual Dispose() calls' directive for LOCAL resource usage, since CA1001 is about a class exposing Dispose for resources it owns as fields, not about how a method-local IDisposable is released.
  - now: CA1001 (Types that own disposable fields should be disposable) is a related but distinct rule about a type's own Dispose implementation, not about wrapping local IDisposable usage in using; it does not conflict with asking for using on LOCAL resources, since CA1001 is about a class exposing Dispose for resources it owns as fields, not about how a method-local IDisposable is released. CA2000 and CA1001 are off by default in .NET 10 and .NET 11, so the project has to turn them on.
- `title`
  - was: Resources implementing IDisposable are managed via using statements or using declarations; no manual Dispose() calls or naked instantiation
  - now: Resources implementing IDisposable are managed via using statements or using declarations; a manual Dispose() only where using cannot express who owns the object
- `sources.url`
  - now: https://learn.microsoft.com/en-us/dotnet/core/extensions/dependency-injection/guidelines
- `sources.title`
  - now: Dependency injection guidelines: .NET (the container disposes the services it creates) | Microsoft Learn
- `option.using-declarations.directive`
  - was: No manual Dispose() calls; no try-finally blocks.
  - now: Types that implement IAsyncDisposable use `await using`. A method that returns the disposable object, hands it to a new owner or keeps it in a field does not wrap it in using: it disposes the object itself only when it fails before the handover. Services from the DI container are never disposed by the code that receives them. HttpClient instances from IHttpClientFactory need no using.
- `option.using-declarations.remediation`
  - was: Wrap the IDisposable resource in a using declaration (using var resource = ...;) so it is disposed automatically when the enclosing block exits, and remove any manual Dispose() call or naked instantiation without a using scope.
  - now: Wrap the IDisposable resource in a using declaration (using var resource = ...;) so it is disposed automatically when the enclosing block exits (await using for IAsyncDisposable), and remove the manual Dispose() call. Leave an object alone that the method returns or that the DI container owns.
- `option.manual-dispose.label`
  - was: manage Dispose manually via try-finally
  - now: manage Dispose manually via try-finally for an object that never leaves the method
- `option.manual-dispose.directive`
  - was: IDisposable objects are created and then released in an explicit try-finally block: `try { ... } finally { resource?.Dispose(); }`.
  - now: IDisposable objects that never leave the method are created and then released in an explicit try-finally block: `try { ... } finally { resource?.Dispose(); }`.
- `option.manual-dispose.why`
  - was: Only used when using is unavailable (legacy C# versions).
  - now: A method that returns the disposable object needs try-finally, so that case is not part of this option.

### CSHARP-TESTING-XUNIT-CONSTRUCTOR-ISOLATION-1

- `option.constructor-dispose-then-fixture.directive`
  - was: Per-test dependencies are instantiated in the test class constructor and disposed in Dispose() or DisposeAsync(). The test class implements IDisposable or IAsyncLifetime (xUnit v2+) as needed.
  - now: This applies to xUnit projects; MSTest and NUnit projects use their own setup and teardown attributes and are out of scope. Per-test dependencies are instantiated in the test class constructor (or in a helper method when tests need different setup) and disposed in Dispose() or DisposeAsync(). The test class implements IDisposable, IAsyncLifetime or in xUnit v3 IAsyncDisposable as needed.
- `option.nunit-msstyle-setup-teardown.label`
  - was: use [TestInitialize]/[SetUp] + [TestCleanup]/[TearDown] attributes (MSTest/NUnit style)
  - now: write MSTest or NUnit style setup methods in an xUnit project
- `option.nunit-msstyle-setup-teardown.directive`
  - was: Annotate setup methods with [TestInitialize] (MSTest) or [SetUp] (NUnit) and teardown with [TestCleanup]/[TearDown].
  - now: An xUnit project holds setup or teardown methods in the style of [TestInitialize] or [SetUp] that nothing in xUnit calls. MSTest and NUnit projects are not part of this option, because these attributes are the documented way there.
- `option.nunit-msstyle-setup-teardown.why`
  - was: These attributes don't exist in xUnit; their NUnit/MSTest equivalents produce hidden shared state that breaks test isolation. xUnit's constructor+Dispose pattern is explicit and safer.
  - now: These attributes don't exist in xUnit, so nothing runs the setup before a test. xUnit's constructor+Dispose pattern is explicit and safer.

### CSHARP-EFCORE-NO-LAZY-LOADING-1

- `decision.why`
  - was: Disabling lazy loading makes every navigation property access that has not been explicitly loaded return null or an empty collection, which is a loud, immediate signal that the relationship was not loaded. The failure mode that surfaces the missing Include in a test or in dev, not in production under load.
  - now: Disabling lazy loading makes every navigation property access that has not been explicitly loaded return null or an empty collection. A null fails at once. An empty collection looks like real data, so tests have to check the loaded content.
- `option.lazy-loading-disabled.directive`
  - was: Navigation properties on entity classes are not declared virtual (removing the proxy interception point).
  - now: No entity takes an ILazyLoader. A virtual navigation property alone is not a fault, because nothing loads it lazily until UseLazyLoadingProxies() is called.
- `option.lazy-loading-disabled.remediation`
  - was: Remove the UseLazyLoadingProxies() call and the virtual modifier from navigation properties, and load the related data explicitly via .Include()/.ThenInclude() at query time or an explicit context.Entry(entity).Reference/Collection.LoadAsync() call.
  - now: Remove the UseLazyLoadingProxies() call (or the ILazyLoader parameter of the entity) and load the related data explicitly via .Include()/.ThenInclude() at query time or an explicit context.Entry(entity).Reference/Collection.LoadAsync() call.
- `option.lazy-loading-enabled-proxies.directive`
  - was: UseLazyLoadingProxies() is called in DbContext configuration. Navigation properties are declared virtual.
  - now: UseLazyLoadingProxies() is called in DbContext configuration and navigation properties are virtual.

### CSHARP-ASPNETCORE-CORS-EXPLICIT-1

- `decision.why`
  - was: For an API that uses cookies, sessions, or tokens (any API that distinguishes one user from another), AllowAnyOrigin() combined with AllowCredentials() is both a specification violation (browsers reject this combination) and a security signal: any page on any domain can make credentialed cross-origin requests to the API, which defeats the browser's same-origin policy protection against CSRF-equivalent attacks. Naming origins explicitly, by reading the allowed list from configuration, means the policy is environment-specific (dev allows localhost, production allows the production domain), the policy is auditable in one place, and a misconfiguration is a startup error rather than a silent policy gap.
  - now: For an API that uses cookies, sessions, or tokens (any API that distinguishes one user from another), AllowAnyOrigin() combined with AllowCredentials() is an insecure configuration for which ASP.NET Core returns an invalid CORS response. Getting around that check with SetIsOriginAllowed(_ => true) and AllowCredentials() works in the browser and is worse: any page on any domain can then make credentialed requests to the API and read the answers. Naming origins explicitly, by reading the allowed list from configuration, means the policy is environment-specific (dev allows localhost, production allows the production domain), the policy is auditable in one place, and a missing origin shows up as a blocked request in the browser and not as open access.
- `option.explicit-named-origins.directive`
  - was: AllowAnyOrigin().AllowCredentials() is forbidden unconditionally.
  - now: AllowAnyOrigin() or SetIsOriginAllowed(_ => true) together with AllowCredentials() is forbidden unconditionally.
- `option.explicit-named-origins.remediation`
  - was: Replace the CORS policy with a named policy that lists explicit allowed origins read from configuration, rather than AllowAnyOrigin or no policy at all.
  - now: Replace the CORS policy with a named policy that lists explicit allowed origins read from configuration, rather than AllowAnyOrigin or SetIsOriginAllowed(_ => true).
- `option.allow-any-origin.label`
  - was: AllowAnyOrigin CORS policy applied globally
  - now: CORS policy that lets every origin in, applied globally
- `option.allow-any-origin.directive`
  - was: CORS is configured via policy.AllowAnyOrigin().AllowAnyMethod().AllowAnyHeader() and applied globally.
  - now: CORS is configured via policy.AllowAnyOrigin(), or via SetIsOriginAllowed(_ => true) with AllowCredentials(), and applied globally.
- `option.allow-any-origin.why`
  - was: Access-Control-Allow-Origin: * is returned on every response, so any page on any domain can read this API's responses from a visitor's browser. On endpoints that authenticate with cookies or credential headers the browser rejects the combination outright and the API simply breaks; where it does not, the same-origin protection that stops a hostile page from reading a logged-in user's data is gone.
  - now: Every origin is let in, so any page on any domain can read this API's responses from a visitor's browser. AllowAnyOrigin() with AllowCredentials() gives an invalid CORS response, so sign-in by cookie breaks. SetIsOriginAllowed(_ => true) with AllowCredentials() works for every origin, so a hostile page can read the data of a user who is signed in.

### CSHARP-ASPNETCORE-ASYNC-ACTIONS-1

- `qualifies`
  - was: Enforced by Roslyn analyzers (AsyncFixer, Microsoft.VisualStudio.Threading.Analyzers) that flag synchronous action methods whose bodies call async code via .Result or .Wait().
  - now: Enforced by Roslyn analyzers (AsyncFixer, Microsoft.VisualStudio.Threading.Analyzers) that flag blocking calls inside async methods (AsyncFixer02), async void methods (AsyncFixer03) and synchronous waits on tasks (VSTHRD002).
- `option.async-task-actions.why`
  - was: Async actions release the thread-pool thread during I/O wait, allowing the server to handle many concurrent requests with a bounded thread count, and avoid the deadlock risk of sync-over-async in ASP.NET's synchronization context.
  - now: Async actions release the thread-pool thread during I/O wait, allowing the server to handle many concurrent requests with a bounded thread count, and avoid thread-pool starvation.
- `option.sync-actions-blocking.label`
  - was: Synchronous actions that call async code via .Result or .Wait()
  - now: Synchronous actions that block on I/O or on async code via .Result or .Wait()
- `option.sync-actions-blocking.directive`
  - was: Actions are declared void or T (not Task) and call async service methods synchronously via .Result or .GetAwaiter().GetResult().
  - now: Actions are declared void or T (not Task) and perform I/O synchronously or call async service methods via .Result, .Wait() or .GetAwaiter().GetResult(), in the action itself or in the data-access layer below it.
- `option.sync-actions-no-async-dependencies.label`
  - was: Synchronous actions that call only synchronous service methods
  - now: Synchronous actions that only compute and perform no I/O
- `option.sync-actions-no-async-dependencies.directive`
  - was: Actions are declared synchronously and service methods they call are also synchronous; async is introduced only at the data-access layer and wrapped synchronously before crossing the service boundary.
  - now: Actions are declared synchronously, and neither the action nor anything it calls performs I/O or waits on a Task.
- `option.sync-actions-no-async-dependencies.why`
  - was: Avoids async complexity at the cost of blocking threads for every I/O call; scales poorly beyond low concurrency. Acceptable for truly CPU-only endpoints with no I/O dependency.
  - now: Right for endpoints that only compute. An action that performs I/O synchronously blocks a thread on every call and does not belong to this option.

### CSHARP-ASPNETCORE-MINIMAL-API-VS-CONTROLLERS-1

- `decision.why`
  - was: ASP.NET Core supports two first-class routing styles, and the right one follows from the kind of service being built and the investment the project already has, not from a presumed winner.
  - now: ASP.NET Core supports two first-class routing styles, and either can be right. Microsoft recommends starting with Minimal APIs for most projects and taking controllers when the app needs what they offer natively, such as model binding extensibility, IModelValidator, application parts or OData. An established controller codebase is a reason of our own to stay with controllers.
- `option.minimal-apis-throughout.directive`
  - was: Validation occurs via the filter pipeline (AddEndpointFilter) or via a service-layer contract, not scattered per-handler.
  - now: Validation uses the built-in AddValidation() (ASP.NET Core 10 and later), the filter pipeline (AddEndpointFilter) or a service-layer contract and is not scattered over the handlers.
- `sources.url`
  - was: https://learn.microsoft.com/en-us/aspnet/core/fundamentals/apis?view=aspnetcore-9.0
  - now: https://learn.microsoft.com/en-us/aspnet/core/fundamentals/apis?view=aspnetcore-10.0

### CSHARP-ASPNETCORE-THIN-CONTROLLERS-1

- `decision.why`
  - was: The logic is only reachable through an HTTP request, so it cannot be unit-tested without wiring up an HTTP context, spinning up the framework or using integration-test infrastructure.
  - now: The logic is only reachable through an HTTP request, so every test of a rule has to go through the controller and its HTTP result types.
- `option.fat-controllers-inline-logic.why`
  - was: Logic placed inside a controller action is reachable only through an HTTP request, so it cannot be unit-tested without framework infrastructure and cannot be reused from a background job or a second endpoint without being copied.
  - now: Logic placed inside a controller action is reachable only through an HTTP request, so every test of a rule has to go through the controller, and a background job or a second endpoint cannot reuse it without a copy.
- `option.no-repository-over-ef-core.why`
  - was: Acceptable when the project has no concrete need to mock data access below the service layer (tests use an in-memory or SQLite provider instead) or to abstract over multiple storage backends; teams that do need that seam should keep an explicit repository interface.
  - now: Acceptable when the project has no concrete need to mock data access below the service layer (tests run against the real database engine instead, which the EF Core documentation prefers to a SQLite or in-memory stand-in) or to abstract over multiple storage backends; teams that do need that seam should keep an explicit repository interface.

### CSHARP-EFCORE-NO-NPLUS1-1

- `decision.why`
  - was: With lazy loading enabled (the default before EF Core 2.1, and available via the proxies package), this happens silently and invisibly: the first access to a navigation property issues a database round-trip, and a foreach over 100 entities produces 101 queries. With lazy loading disabled, the same access produces a null navigation property, which is a bug but a loud one.
  - now: With lazy loading enabled (off by default in EF Core, available since version 2.1 through the proxies package), this happens silently and invisibly: the first access to a navigation property issues a database round-trip, and a foreach over 100 entities produces 101 queries. With lazy loading disabled, the same access produces a null reference or an empty collection.
- `decision.why`
  - now: When one query includes several collections, the joins repeat the parent row for every child; a projection or a split query (AsSplitQuery) avoids that.
- `option.eager-load-or-project.why`
  - was: Explicit Include or projection makes the loading strategy visible at the query site, eliminates unintended round-trips and loads exactly the data required.
  - now: Explicit Include or projection makes the loading strategy visible at the query site, eliminates unintended round-trips. A projection loads only the columns it names, while an Include loads whole entities and several included collections multiply the rows unless the query is split (AsSplitQuery).

### CSHARP-EFCORE-MIGRATIONS-CHECKED-IN-1

- `decision.why`
  - was: Applying migrations at application startup (Database.Migrate() in Program.cs) is a common pattern but has a failure mode under horizontal scaling: two instances starting simultaneously both attempt to apply the same migration, producing locking contention or a double-apply error. Applying migrations as a pre-deploy step (a migration job, EF Bundles, or a CI/CD pipeline step that runs dotnet ef database update before the new binary is deployed) decouples schema changes from application startup and allows a single migration run per deployment.
  - now: Applying migrations at application startup (Database.Migrate() in Program.cs) is a common pattern but has a failure mode under horizontal scaling: before EF Core 9, two instances starting at the same time could both apply the same migration. Since EF Core 9 a database-wide lock prevents that, but the running app still needs the right to change the schema and nobody reviews the SQL first. Applying migrations as a pre-deploy step (an EF Core migration bundle for automation, or a SQL script where someone reviews the SQL, applied before the new binary is deployed) decouples schema changes from application startup and allows a single migration run per deployment.
- `option.migrations-in-source-control.directive`
  - was: Migrations are applied as a pre-deploy step (migration runner job, EF Bundle or pipeline step), not inside Program.cs.
  - now: Migrations are applied as a pre-deploy step (an EF Core migration bundle, a SQL script or another pipeline step), not inside Program.cs.
- `option.migrations-in-source-control.why`
  - was: Checked-in migrations are reviewable, reproducible and deployable independently of application startup; a pre-deploy runner avoids startup-time migration races under horizontal scaling.
  - now: Checked-in migrations are reviewable, reproducible and deployable independently of application startup; a pre-deploy step keeps the right to change the schema out of the running app.
- `option.migrate-on-startup.why`
  - was: Simpler to configure than a separate deployment step; races under concurrent restarts can cause locking errors on the migration history table. Acceptable for single-instance deployments where startup races do not occur.
  - now: Simpler to configure than a separate deployment step; EF Core 9 and later take a database-wide lock, so concurrent starts no longer race. Acceptable when the app may hold the right to change the schema and nobody has to review the SQL first.

### CSHARP-EFCORE-PARAMETERIZED-LINQ-1

- `decision.why`
  - was: The fix is FromSqlInterpolated($'SELECT * FROM Users WHERE Name = {name}'), which accepts a FormattableString and extracts the format arguments as parameters: visually identical but semantically safe.
  - now: The fix is FromSql($'SELECT * FROM Users WHERE Name = {name}'), or FromSqlInterpolated before EF Core 7, which accepts a FormattableString and extracts the format arguments as parameters: visually identical but semantically safe.
- `option.linq-parameters-and-interpolated-sql.label`
  - was: FromSqlInterpolated or SqlParameter for raw SQL
  - now: FromSql or SqlParameter for raw SQL
- `option.linq-parameters-and-interpolated-sql.directive`
  - was: When raw SQL is necessary, FromSqlInterpolated (FormattableString) and ExecuteSqlInterpolated are used instead of their Raw counterparts, so format arguments are automatically bound as parameters.
  - now: When raw SQL is necessary, FromSql, ExecuteSql and SqlQuery with an interpolated string are used instead of their Raw counterparts (FromSqlInterpolated and ExecuteSqlInterpolated do the same), so the values are automatically bound as parameters.
- `option.linq-parameters-and-interpolated-sql.remediation`
  - was: Replace the raw SQL call built with string interpolation or concatenation with FromSqlInterpolated (or ExecuteSqlInterpolated) using a FormattableString, or migrate the query to LINQ where possible so EF Core parameterizes it automatically.
  - now: Replace the raw SQL call built with string interpolation or concatenation with FromSql (or ExecuteSql) and an interpolated string, or migrate the query to LINQ where possible so EF Core parameterizes it automatically.
- `option.linq-parameters-and-interpolated-sql.why`
  - was: FromSqlInterpolated extends the same guarantee to raw SQL via FormattableString parameter extraction.
  - now: FromSql extends the same guarantee to raw SQL via FormattableString parameter extraction.

### CSHARP-RECORDS-IMMUTABILITY-1

- `decision.why`
  - was: Records (C# 9+) are immutable value types that automatically generate Equals, GetHashCode, ToString and a deconstructor based on properties. A record's properties are init-only by default (can be set during construction but never reassigned), making the entire type immutable. Immutable classes (with private setters or init-only properties) provide the same benefits.
  - now: Records (C# 9+) are types with value equality (a record class is a reference type, a record struct is a value type) that automatically generate Equals, GetHashCode and ToString. The positional properties of a record class and of a readonly record struct are init-only, those of a plain record struct are read-write. An init-only property does not make the object it refers to immutable. Immutable classes (with get-only or init-only properties) provide the same benefits.
- `option.records-and-immutable-classes.directive`
  - was: Data transfer objects, API request/response models and value types are records (record class or record struct).
  - now: Data transfer objects, API request/response models and value types are records (record class or readonly record struct).
- `option.records-and-immutable-classes.remediation`
  - was: Convert this DTO or value type from a mutable class with public setters to a record (record class or record struct), or to a class with init-only properties if the project targets pre-C# 9.
  - now: Convert this DTO or value type from a mutable class with public setters to a record (record class or readonly record struct), or to a class with get-only properties set in the constructor if the project targets pre-C# 9.
- `option.immutable-with-manual-copy.directive`
  - was: Classes are immutable (init-only properties) but modifications are done by creating a new instance via a copy constructor or with-expressions. Example: `var updated = person with { Name = "Alice" };`
  - now: Classes are immutable (init-only properties) but modifications are done by creating a new instance via a copy constructor or a method that returns a changed copy. Example: `var updated = person.WithName("Alice");`
- `option.immutable-with-manual-copy.why`
  - was: Necessary for older C# versions (pre-9.0) or to maintain a specific class hierarchy.
  - now: Necessary where the type cannot be a record.

### CSHARP-IENUMERABLE-COLLECTIONS-1

- `title`
  - was: Methods return IEnumerable<T> or ICollection<T> instead of arrays or List<T>; callers should not couple to concrete collection types
  - now: Public methods return a read-only collection type (or a mutable one on purpose) instead of arrays or List<T>; callers should not couple to concrete collection types
- `option.return-abstract-collections.label`
  - was: return IEnumerable<T>, ICollection<T> or IReadOnlyList<T> from public methods
  - now: return IEnumerable<T> or IReadOnlyList<T> from public methods, ICollection<T> only where callers may change the data
- `option.return-abstract-collections.remediation`
  - was: Change the public method's return type from a concrete a List or array to the abstract type the caller actually needs (IEnumerable for streaming, IReadOnlyList or ICollection for known-size read access).
  - now: Change the public method's return type from a concrete List or array to the abstract type the caller actually needs (IEnumerable for streaming, IReadOnlyCollection or IReadOnlyList for known-size read access).
- `option.return-concrete-with-defensive-copy.why`
  - was: Acceptable for small collections or when safety outweighs performance; use IEnumerable<T> for better efficiency and the same safety guarantee.
  - now: Acceptable for small collections or when safety outweighs performance; a read-only wrapper such as List<T>.AsReadOnly() needs no copy and also blocks changes.

### CSHARP-SMALL-FOCUSED-INTERFACES-1

- `decision.why`
  - was: A class implementing a fat interface is tightly coupled to more behavior than it needs, making it harder to mock in tests (the test must set up all methods even if only one is used), harder to document (the interface contract is vague), and harder to refactor (changing the interface breaks all implementations).
  - now: A class implementing a fat interface is tightly coupled to more behavior than it needs, making it harder to mock in tests (the test double carries methods that the test does not need), harder to document (the interface contract is vague), and harder to refactor (changing the interface breaks all implementations).
- `option.small-focused-interfaces.label`
  - was: design interfaces with 1-5 related methods; split unrelated concerns
  - now: design interfaces around one purpose; split unrelated concerns
- `option.small-focused-interfaces.directive`
  - was: ILogger has Log;
  - now: IDisposable has Dispose;
- `option.fat-interfaces.why`
  - was: Forces unnecessary coupling; clients depend on methods they do not use; tests must mock all methods even if only one is relevant.
  - now: Forces unnecessary coupling; clients depend on methods they do not use; test doubles carry methods that the test does not need.

### CSHARP-TESTING-MOCK-AT-BOUNDARY-1

- `qualifies`
  - was: When production code depends on a static reference (DateTime.Now, File.Exists) that makes tests non-deterministic, a seam interface (e.g. IDateTimeProvider) is introduced and injected via the constructor, then stubbed in tests.
  - now: When production code depends on a static reference (DateTime.Now, File.Exists) that makes tests non-deterministic, a seam (TimeProvider for time, an own interface for the rest) is injected via the constructor, then stubbed in tests.
- `decision.why`
  - was: The fix is to introduce IDateTimeProvider, inject it, and stub it in the test, giving the test full control of the system under test.
  - now: Its fix is an own interface, IDateTimeProvider, that is injected and stubbed in the test; since .NET 8 the built-in TimeProvider with FakeTimeProvider does the same, giving the test full control of the system under test.
- `option.mock-at-infrastructure-boundary.label`
  - was: mock only interface-based boundaries (repositories, HTTP clients, time providers); test production logic directly
  - now: mock only boundaries (repositories, HTTP clients, time providers); test production logic directly
- `option.mock-at-infrastructure-boundary.directive`
  - was: Dependencies injected into a class under test via constructor injection are represented as interfaces.
  - now: Dependencies injected into a class under test via constructor injection are represented as interfaces or as an abstract class that .NET provides for this, such as TimeProvider.
- `option.mock-at-infrastructure-boundary.directive`
  - was: Introduce seam interfaces (IDateTimeProvider, IFileSystem) for non-injectable static calls that would otherwise create non-determinism.
  - now: Use TimeProvider with FakeTimeProvider for time and introduce seam interfaces (IFileSystem) for other non-injectable static calls that would otherwise create non-determinism.
- `option.mock-at-infrastructure-boundary.remediation`
  - was: Change the dependency being mocked from a concrete class to an interface representing the infrastructure boundary (repository, HTTP client, time provider) and mock only that interface with Moq while exercising the real production class's logic directly.
  - now: Change the dependency being mocked from a concrete class to an interface, or to a .NET abstract class such as TimeProvider, that represents the infrastructure boundary (repository, HTTP client, time provider) and mock only that boundary with Moq while exercising the real production class's logic directly.
- `option.mock-at-infrastructure-boundary.remediation`
  - was: Verify by confirming the test still passes when the concrete infrastructure implementation is unavailable, since only the interface is mocked.
  - now: Verify by confirming the test still passes when the concrete infrastructure implementation is unavailable, since only the boundary is mocked.

### CSHARP-TESTING-NAMING-METHOD-SCENARIO-RESULT-1

- `decision.why`
  - was: Microsoft's official unit-testing best-practices documentation mandates this three-part structure ('Name of the method being tested / Scenario under which it is being tested / Expected behavior when the scenario is invoked') and provides before/after examples.
  - now: Microsoft's official unit-testing best-practices documentation recommends this three-part structure ('Name of the method being tested / Scenario under which the method is being tested / Expected behavior when the scenario is invoked') and provides before/after examples.
- `option.given-when-then.why`
  - was: Works well with BDD tooling (SpecFlow) but adds noise for pure unit tests; the three-segment MethodName_Scenario_Result is more idiomatic in plain xUnit.
  - now: Works well with BDD tooling (Reqnroll, the successor of SpecFlow) but adds noise for pure unit tests; the three-segment MethodName_Scenario_Result is more idiomatic in plain xUnit.

### CSHARP-TESTING-SEPARATE-UNIT-PROJECT-1

- `decision.why`
  - was: Microsoft's ASP.NET Core integration-test documentation explicitly states: 'Separating the tests helps ensure that infrastructure testing components aren't accidentally included in the unit tests.' The industry convention, reflected in all major .NET templates, is: MyApp.UnitTests.csproj and MyApp.IntegrationTests.csproj, each in its own directory, both added to the solution.
  - now: Microsoft's ASP.NET Core integration-test documentation asks for different projects so that infrastructure testing components do not end up in the unit tests. A common convention is: MyApp.UnitTests.csproj and MyApp.IntegrationTests.csproj, each in its own directory, both added to the solution.

## Wave 2

### CSHARP-ASPNETCORE-OPTIONS-PATTERN-1

- `decision.why`
  - was: The Options pattern replaces this with a typed POCO bound from configuration in Program.cs: the section is bound once, validated at startup (via ValidateOnStart or DataAnnotations), and injected as IOptions<T>.
  - now: The Options pattern replaces this with a typed POCO bound from configuration in Program.cs: the section is bound once, validated at startup (via ValidateOnStart, which runs the declared checks), and injected as IOptions<T>.
- `option.options-pattern-ioptionst.directive`
  - was: The section is bound in Program.cs via builder.Services.Configure<MyOptions>(builder.Configuration.GetSection('MySection')) and startup validation is enabled via .ValidateOnStart() or ValidateDataAnnotations().
  - now: The section is bound in Program.cs via builder.Services.AddOptions<MyOptions>().Bind(builder.Configuration.GetSection('MySection')).ValidateDataAnnotations().ValidateOnStart(). ValidateDataAnnotations() declares the checks and ValidateOnStart() runs them at startup, so both are needed for required settings.
- `option.options-pattern-ioptionst.directive`
  - now: A documented default for an optional setting is fine, as a property initializer or as the second argument of GetValue in Program.cs. A secret or a setting that protects the app is not optional.
- `option.options-pattern-ioptionst.remediation`
  - was: Define a POCO class for this configuration section, bind it with builder.Services.Configure for that options type against builder.Configuration.GetSection("SectionName") and enable startup validation with ValidateOnStart() or ValidateDataAnnotations().
  - now: Define a POCO class for this configuration section, register it with builder.Services.AddOptions for that type, then call Bind(builder.Configuration.GetSection("SectionName")), ValidateDataAnnotations() and ValidateOnStart().
- `option.hardcoded-fallbacks.label`
  - was: Configuration values are read via IConfiguration with hardcoded fallbacks
  - now: Required configuration values are read via IConfiguration with hardcoded fallbacks
- `option.hardcoded-fallbacks.directive`
  - was: Services read configuration values via GetValue<T>('Key', defaultValue) with hardcoded fallbacks, so missing keys silently resolve to the default rather than failing.
  - now: Services read configuration values via GetValue<T>('Key', defaultValue) with hardcoded fallbacks for settings the service cannot run without, so missing keys silently resolve to the default rather than failing. A documented default for an optional setting is not meant here.

### CSHARP-NULLABLE-REFERENCE-TYPES-1

- `qualifies`
  - was: Conformance holds when nullable reference types are enabled globally (not just in files via #nullable) and the build treats warnings as errors.
  - now: Conformance holds when nullable reference types are enabled globally (not just in files via #nullable) and the build treats nullable warnings as errors.
- `option.nullable-ref-types-enabled.directive`
  - was: Warnings are treated as errors in the build (via <WarningLevel>4</WarningLevel> and <TreatWarningsAsErrors>true</TreatWarningsAsErrors>) so that null-unsafe code cannot compile.
  - now: Warnings are treated as errors in the build (via <TreatWarningsAsErrors>true</TreatWarningsAsErrors> or <WarningsAsErrors>nullable</WarningsAsErrors>, with WarningLevel left at its default) so that code with a nullable warning cannot compile. In a large project a migration that goes file by file with #nullable directives also passes, as long as it is under way and ends with this setting for the whole project.
- `option.partial-nrt.directive`
  - was: #nullable enable/disable directives are used on a per-file basis, or NRT is enabled in only some projects in a multi-project solution.
  - now: #nullable enable/disable directives are used on a per-file basis, or NRT is enabled in only some projects in a multi-project solution, and no migration is under way that ends with the setting in every project file.
- `sources.url`
  - now: https://learn.microsoft.com/en-us/dotnet/csharp/advanced-topics/update-applications/nullable-migration-strategies
- `sources.title`
  - now: Nullable migration strategies: C# | Microsoft Learn

### RUST-SQLX-COMPILE-CHECKED-QUERIES-1

- `title`
  - was: Use the sqlx::query! macro for compile-time SQL validation; never use format! to build SQL strings
  - now: Use the sqlx::query! macro for compile-time SQL validation; never put values into SQL with format!
- `decision.why`
  - was: sqlx::query! is a compile-time macro that checks SQL syntax and column names against the live database schema at build time.
  - now: sqlx::query! is a compile-time macro that checks SQL syntax and column names against the database schema at build time (a live database or the saved `.sqlx` data).
- `decision.why`
  - was: When SQL is built dynamically at runtime, typos in column names, missing joins, or SQL injection vulnerabilities can slip past the compiler. sqlx::query! also binds parameters via ? placeholders and macro argument substitution, which prevents SQL injection.
  - now: When SQL is built dynamically at runtime, typos in column names, missing joins, or SQL injection vulnerabilities can slip past the compiler. sqlx::query! also binds parameters via placeholders (`$1` for Postgres, `?` for MySQL and SQLite) and macro argument substitution, which prevents SQL injection.
- `option.use-sqlx-query-macro.directive`
  - was: Parameters are bound using placeholders (?) and macro arguments. SQL strings are never built with format!, string concatenation or string interpolation.
  - now: Parameters are bound using placeholders (`$1` for Postgres, `?` for MySQL and SQLite) and macro arguments. Values never enter SQL through format!, string concatenation or string interpolation. A query whose shape is known only at run time uses `QueryBuilder` with `push_bind` for every value, because `push` adds text as it is. The alternative is `AssertSqlSafe` around text whose identifiers were checked against a fixed list and whose values are bound; the wrapper itself checks nothing.
- `option.use-format-or-string-interpolation.directive`
  - was: Parameters are inserted directly into the SQL string or bound afterward.
  - now: Values or unchecked identifiers are inserted directly into the SQL string, also with `QueryBuilder::push` or inside `AssertSqlSafe`. Text made of checked parts with bound values is not this option.
- `option.use-format-or-string-interpolation.why`
  - was: Bypasses compile-time SQL validation entirely: typos in column names, missing joins and SQL injection vulnerabilities all slip past the compiler and surface only at runtime, often in production; there is no structural defense against inserting user input directly into the SQL string.
  - now: Bypasses compile-time SQL validation entirely: typos in column names, missing joins and SQL injection vulnerabilities all slip past the compiler and surface only at runtime, often in production; since sqlx 0.9 such text only compiles inside `AssertSqlSafe`, which checks nothing itself.
- `sources.url`
  - now: https://docs.rs/sqlx/latest/sqlx/struct.QueryBuilder.html
- `sources.title`
  - now: sqlx::QueryBuilder: SQL built at run time with push_bind for every value

### RUST-AXUM-MIDDLEWARE-TOWER-1

- `decision.why`
  - was: Logging, tracing, authentication, rate limiting, CORS, request/response compression, and other concerns that apply to many routes should live as middleware in the tower ecosystem, not duplicated inline in each handler.
  - now: Logging, tracing, authentication, rate limiting, CORS, request/response compression, and other concerns that apply to many routes should live as middleware in the tower ecosystem (authentication and authorization may also live in an extractor that the handler names), not duplicated inline in each handler.
- `option.tower-middleware-for-cross-cutting-concerns.directive`
  - now: An extractor in the handler's signature that rejects the request also satisfies the rule for authentication and authorization, but it protects only the handlers that name it. An extractor that lets everyone in, such as an `Option` of the user, does not count.
- `option.cross-cutting-concerns-inline-in-handlers.directive`
  - now: A check made by an extractor that rejects the request is not this option.

### RUST-AXUM-TIMEOUT-LIMITS-1

- `decision.why`
  - was: Note that axum has shipped a default body-size limit since 0.6: the Router's json/bytes/string extractors are wrapped with tower_http's/axum's DefaultBodyLimit layer, which rejects bodies over 2 MB unless explicitly overridden with DefaultBodyLimit::max(n) or disabled with DefaultBodyLimit::disable().
  - now: Note that axum has shipped a default body-size limit since 0.6: the Bytes extractor and those built on it (String, Json and Form) refuse bodies over 2 MB by themselves, while code that reads the raw body stream gets no limit. The 2 MB limit holds unless explicitly overridden with DefaultBodyLimit::max(n) or disabled with DefaultBodyLimit::disable().
- `option.configure-timeouts-and-body-limits.directive`
  - was: The Axum application configures a request timeout (via middleware or by wrapping handlers in tokio::time::timeout) and a body size limit (via the axum::extract::DefaultBodyLimit layer, which has applied a 2 MB default since axum 0.6, or custom extractors that reject bodies above a threshold). Where the default 2 MB limit is not appropriate, it is overridden explicitly with DefaultBodyLimit::max(n) rather than left unconsidered.
  - now: The Axum application configures a request timeout (via tower_http's `TimeoutLayer::with_status_code` or by wrapping handlers in tokio::time::timeout) and a body size limit (via the axum::extract::DefaultBodyLimit layer, which has applied a 2 MB default since axum 0.6, or custom extractors that reject bodies above a threshold). Where the default 2 MB limit is not appropriate, it is overridden explicitly with DefaultBodyLimit::max(n), where n is a size the service can hold in memory. `DefaultBodyLimit::disable()` is right only together with another limit, such as `RequestBodyLimitLayer`. Leaving the 2 MB default in place is fine where bodies are read through Bytes, String, Json or Form; code that reads the raw body stream needs a `RequestBodyLimitLayer`.
- `option.no-timeout-or-limit-configuration.directive`
  - was: The application does not configure request timeouts or body size limits, relying on the OS and network layer to eventually close connections.
  - now: The application configures no request timeout, disables the default body limit without another limit in its place or reads raw body streams without a `RequestBodyLimitLayer`. Leaving the 2 MB default in place is not this option.

### RUST-TOKIO-NO-STD-MUTEX-ACROSS-AWAIT-1

- `title`
  - was: Do not hold a std::sync::Mutex lock across await points; use tokio::sync::Mutex
  - now: Do not hold a std::sync::Mutex guard across an await point: drop it first or use tokio::sync::Mutex
- `decision.why`
  - was: std::sync::Mutex is designed for synchronous code.
  - now: std::sync::Mutex is fine and often preferred in async code when it guards plain data and its guard is dropped before the next await.
- `option.use-tokio-mutex-for-async-code.label`
  - was: Use tokio::sync::Mutex in async code
  - now: Hold no std guard across an await; use tokio::sync::Mutex where a lock must span one
- `option.use-tokio-mutex-for-async-code.directive`
  - was: Any lock held across an await point uses tokio::sync::Mutex (or tokio::sync::RwLock), not std::sync::Mutex. std::sync::Mutex is only used in synchronous code that does not await.
  - now: Any lock held across an await point uses tokio::sync::Mutex (or tokio::sync::RwLock), not std::sync::Mutex. std::sync::Mutex may be used in async code as long as its guard is dropped before the next await.
- `option.use-std-mutex-in-async-code.label`
  - was: Use std::sync::Mutex in async code
  - now: Hold a std::sync::Mutex guard across an await
- `option.use-std-mutex-in-async-code.directive`
  - was: std::sync::Mutex is used even if locks may be held across await points, relying on task scheduling and careful programming to avoid deadlocks.
  - now: A std::sync::Mutex guard is held across an await point, relying on task scheduling and careful programming to avoid deadlocks.

### RUST-TOKIO-STRUCTURED-CONCURRENCY-JOINSET-1

- `decision.why`
  - was: tokio::task::JoinSet holds a set of spawned tasks and ensures they are joined (awaited or canceled) before the scope exits. Without JoinSet, a task spawned via tokio::spawn can run past the scope where it was created, leading to orphaned tasks, resource leaks, and subtle bugs where a task outlives its dependencies (e.g., a spawned task tries to access data that has been dropped). JoinSet enforces structured concurrency: all spawned tasks are joined at a well-defined point, and the code path cannot exit until all tasks are accounted for.
  - now: tokio::task::JoinSet holds a set of spawned tasks and aborts them all when it is dropped. It waits for them only where the code calls join_next, join_all or shutdown. Without JoinSet, a task spawned via tokio::spawn can run past the scope where it was created, leading to orphaned tasks, resource leaks, and subtle bugs where a task outlives its dependencies (e.g., a spawned task keeps working for a request that has already ended). JoinSet enforces structured concurrency: all spawned tasks are joined at a well-defined point, and the set aborts what is left if the code path exits early.
- `option.use-joinset-for-structured-concurrency.directive`
  - was: Unstructured tokio::spawn calls that can outlive their scope are avoided. JoinSet::join_all() or iteration over the JoinSet ensures all tasks complete or are canceled.
  - now: A JoinHandle that is kept and awaited, or aborted, is fine too. tokio::spawn calls whose handle is dropped are avoided. JoinSet::join_all() or a join_next() loop waits for all tasks; dropping the set aborts what is left.
- `option.use-joinset-for-structured-concurrency.why`
  - was: JoinSet ensures spawned tasks are joined and prevents orphaned tasks and resource leaks.
  - now: A JoinSet keeps every task it spawned, so the code can wait for all of them, and none is left running when the set is dropped.
- `option.use-unstructured-spawn.directive`
  - was: Tasks are spawned via tokio::spawn without a JoinSet.
  - now: Tasks are spawned via tokio::spawn and the JoinHandle is dropped, so nothing awaits, aborts or tracks them. A handle that is kept and awaited is not this option.
- `option.use-unstructured-spawn.why`
  - was: A spawned task can run past the scope where it was created, producing orphaned tasks, resource leaks and subtle bugs where a task outlives its dependencies; if a task panics, the panic is silently lost rather than being propagated and handled at a well-defined join point.
  - now: A spawned task can run past the scope where it was created, producing orphaned tasks, resource leaks and subtle bugs where a task outlives its dependencies; if a task panics, no caller learns of the panic rather than being propagated and handled at a well-defined join point.
- `option.use-tasktracker-for-dynamic-graceful-shutdown.label`
  - was: Use tokio::task::TaskTracker for a dynamic, long-lived set of tasks with graceful-shutdown semantics
  - now: Use tokio_util::task::TaskTracker for a dynamic, long-lived set of tasks with graceful-shutdown semantics

### RUST-TOKIO-NO-BLOCKING-IN-ASYNC-1

- `option.use-spawn-blocking-for-blocking-calls.directive`
  - was: Any blocking operation (synchronous I/O, CPU work, blocking lock acquisition) is wrapped in tokio::task::spawn_blocking so it runs on a separate thread pool.
  - now: An operation that can hold the thread for a substantial or unbounded time (synchronous I/O, heavy CPU work, a contended lock) is wrapped in tokio::task::spawn_blocking so it runs on a separate thread pool.
- `option.use-spawn-blocking-for-blocking-calls.directive`
  - was: Blocking calls are not made directly inside async functions.
  - now: A std mutex that is held briefly and never across an await needs no wrapping. Many CPU-bound jobs run behind a semaphore or on a CPU pool such as rayon. Work without an end gets its own thread.
- `option.use-block-in-place-when-already-on-a-worker-threa.directive`
  - was: When code that needs to call a blocking operation is already running inside a multi-threaded Tokio runtime's worker thread (not the current-thread runtime, and not inside spawn_blocking's own pool), wrap the blocking section in tokio::task::block_in_place instead of moving it to spawn_blocking. block_in_place tells the runtime to hand off the other tasks queued on that worker thread to a different thread for the duration of the blocking call, avoiding the extra thread hop (and the Send + 'static + channel-back-of-result machinery) that spawn_blocking's separate thread pool requires.
  - now: When code that needs to call a blocking operation is already running inside a multi-threaded Tokio runtime's worker thread (not the current-thread runtime or a LocalSet, where it panics; not inside spawn_blocking's own pool either), wrap the blocking section in tokio::task::block_in_place instead of moving it to spawn_blocking. block_in_place tells the runtime to hand off the other tasks queued on that worker thread to a different thread for the duration of the blocking call, avoiding the extra thread hop (and the Send + 'static + channel-back-of-result machinery) that spawn_blocking's separate thread pool requires.
- `option.use-block-in-place-when-already-on-a-worker-threa.why`
  - was: The trade-offs: block_in_place is unavailable on the current-thread runtime (single worker thread, nowhere to move the other tasks to), it's a relatively heavyweight operation on the runtime itself (not meant for frequent, tiny blocking calls: spawn_blocking's pool amortizes better there), and it only makes sense when you're already inside a spawned async task rather than choosing between the two from scratch.
  - now: The trade-offs: block_in_place is unavailable on the current-thread runtime (single worker thread, nowhere to move the other tasks to), it's a relatively heavyweight operation on the runtime itself (and it suspends any other code that runs in the same task, for example in join!), and it only makes sense when you're already inside a spawned async task rather than choosing between the two from scratch.
- `option.blocking-calls-inline-in-async.directive`
  - was: Blocking operations are called directly inside async functions without spawn_blocking.
  - now: Operations that block for a substantial or unbounded time are called directly inside async functions without spawn_blocking, block_in_place or a pool of their own.

### RUST-TOKIO-CANCELLATION-SAFE-SELECTS-1

- `decision.why`
  - was: If the dropped branch was midway through a database transaction, a partial write, or updating shared state, the system is left in an inconsistent state.
  - now: If the dropped branch was midway through several writes without a transaction, a partial write, or updating shared state, the system is left in an inconsistent state.
- `option.ensure-select-cancellation-safe.directive`
  - was: Before using tokio::select!, reason through what happens if a branch is canceled mid-execution (e.g., due to timeout, shutdown signal or another branch completing).
  - now: A select! over futures that Tokio lists as cancellation safe, such as recv, needs nothing more, and progress lost at shutdown is often harmless. For any other branch, work out what happens if it is canceled mid-execution (e.g., due to timeout, shutdown signal or another branch completing).
- `option.select-branches-not-validated.label`
  - was: Do not validate cancellation safety of select! branches
  - now: select! drops a branch midway and progress that matters is lost
- `option.select-branches-not-validated.directive`
  - was: select! is used without explicit reasoning about what happens if a branch is canceled or times out. The application relies on cleanup code or eventual consistency to handle any partial state.
  - now: A select! can drop a future that is not cancellation safe (such as read_exact, write_all or a function with several separate writes) at a point where the lost progress matters. Nothing restores the partial state. A select! over futures that Tokio lists as cancellation safe is not this option.
- `option.select-branches-not-validated.why`
  - was: If a canceled branch was midway through a database transaction, a partial write or updating shared state, the system is left in an inconsistent state; eventual consistency is not guaranteed in all cases, and the resulting bugs are notoriously hard to reproduce since they surface only under specific timing conditions.
  - now: If a canceled branch was midway through several writes without a transaction, a partial write or updating shared state, the system is left in an inconsistent state; eventual consistency is not guaranteed in all cases, and the resulting bugs are notoriously hard to reproduce since they surface only under specific timing conditions.

### RUST-DOMAIN-6

- `decision.why`
  - now: One enum for the whole crate is fine for a small crate: a match on the variant tells the failures apart and the compiler checks it.
- `decision.why`
  - was: Two shapes are not organizational choices but boundary failures, and are called out as the options to avoid regardless of which organization is chosen: collapsing every category into one grab-bag enum, and erasing types through Box of dyn Error / anyhow or re-exporting a framework's error type. Both defeat exhaustive matching and a stable public surface.
  - now: Two shapes are not organizational choices but boundary failures, and are called out as the options to avoid regardless of which organization is chosen: re-exporting a framework's error type, and returning Box of dyn Error or anyhow from a library crate. The first ties the public surface to the framework's releases and the second defeats exhaustive matching.
- `option.the-crate-exposes-a-single-error-enum-that-mixes.violates`
  - was: true
  - now: (taken out)
- `option.the-crate-exposes-a-single-error-enum-that-mixes.directive`
  - was: the crate exposes a single error enum that mixes every failure category (persistence, validation, business rule, parsing, networking) into one type, rather than splitting failures into category enums or per-aggregate enums
  - now: the crate exposes a single error enum that mixes every failure category (persistence, validation, business rule, parsing, networking) into one type, rather than splitting failures into category enums or per-aggregate enums. Driver-specific or framework-specific errors are still mapped to its own variants and do not appear in the public API.
- `option.the-crate-exposes-a-single-error-enum-that-mixes.why`
  - was: Collapses orthogonal concerns regardless of how the rest of the crate is organized: callers cannot distinguish a validation failure from a persistence failure without inspecting the variant, the single enum's arms accumulate without bound as the crate grows, and a match that handles only one failure surface must either wildcard or exhaustively name unrelated variants.
  - now: The simplest shape for a small crate: one type to import and one match. It gets weaker as the crate grows: callers tell a validation failure from a persistence failure only by the variant, the single enum's arms accumulate without bound as the crate grows, and a match that handles only one failure surface must either wildcard or exhaustively name unrelated variants.
- `option.the-crate-s-public-functions-return-box-of-dyn-e.label`
  - was: Public functions return Box-dyn-Error or anyhow
  - now: Library crate returns Box-dyn-Error or anyhow
- `option.the-crate-s-public-functions-return-box-of-dyn-e.directive`
  - was: the crate's public functions return Box of dyn Error or anyhow Error as their error type, rather than typed enums callers can match on
  - now: a library crate's public functions return Box of dyn Error or anyhow Error as their error type, rather than typed enums callers can match on
- `option.the-crate-s-public-functions-return-box-of-dyn-e.why`
  - was: Eliminates exhaustive matching: consumers cannot recover specific failure modes and the type system stops helping with error handling, which is the entire reason a typed error enum exists at the boundary: independent of whether errors are grouped by category or by aggregate.
  - now: Eliminates exhaustive matching: consumers can only downcast to a type they guess and the type system stops helping with error handling, which is the entire reason a typed error enum exists at the boundary: independent of whether errors are grouped by category or by aggregate.

### RUST-ENTITIES-9

- `title`
  - was: Self-referential FKs: single belongs_to + impl Related<Entity> for Entity
  - now: Self-referential FKs: belongs_to, plus a role-named has_many when the reverse is needed; no impl Related<Entity> for Entity
- `decision.why`
  - was: DeriveRelation cannot disambiguate a has_many pointing at the same Entity as the inverse belongs_to; both directions can't coexist for a self-relation. Trying to declare both belongs_to and has_many variants is blocked by the macro's coherence rule and will not compile, so it is not a viable alternative even if it reads as the more uniform shape. Omitting impl Related entirely is mechanically possible but produces worse ergonomics, because every caller that wants to traverse the relation has to spell out the join inline at the call site rather than going through the framework's relation hooks.
  - now: SeaORM 2.0 supports both directions: a belongs_to with `self_ref` and a has_many that names it through `relation_reverse` or `via_rel`. `impl Related<Entity> for Entity` lets find_related join the table to itself without an alias, so the generator leaves it out.
- `option.self-referential-fks-single-belongs-to-impl-related-entity-for-entity.label`
  - was: Self-referential FKs: single belongs_to + impl Related<Entity> for Entity
  - now: Self-referential FKs: belongs_to, a role-named has_many when needed, no impl Related for itself
- `option.self-referential-fks-single-belongs-to-impl-related-entity-for-entity.directive`
  - was: Declare only the belongs_to (with explicit from/to) and add impl Related<Entity> for Entity. Reverse traversal is done via find().filter(...).
  - now: Declare the belongs_to (with explicit from/to) and, on 2.0, a role-named has_many when the reverse is needed. Do not add impl Related<Entity> for Entity. Traverse with `load_self`, `load_self_many`, the entity loader or a `Linked` struct.
- `option.self-referential-fks-single-belongs-to-impl-related-entity-for-entity.remediation`
  - was: Reduce the self-referential relation to a single belongs_to with explicit from/to, add an impl of the Related trait for the entity itself and do reverse traversal via find().filter(...) rather than a second has_many variant on the same pair or omitting the Related impl entirely.
  - now: Remove the impl of the Related trait for the entity itself. Keep the belongs_to with explicit from/to and load the other rows with `load_self`, `load_self_many`, the entity loader or a `Linked` struct.
- `option.self-referential-fks-single-belongs-to-impl-related-entity-for-entity.remediation`
  - was: Verify by confirming the entity declares exactly one belongs_to for the self-reference and callers use find_related rather than spelling out the join inline.
  - now: Verify by confirming the entity has no impl Related for itself and no caller uses find_related for the self reference.
- `option.self-referential-fks-single-belongs-to-impl-related-entity-for-entity.why`
  - was: DeriveRelation cannot disambiguate a has_many pointing at the same Entity as the inverse belongs_to; both directions can't coexist for a self-relation.
  - now: SeaORM 2.0 supports both directions, and find_related on a self relation joins the table to itself without an alias, which the database rejects.
- `option.the-self-referential-entity-declares-both-a-belo.why`
  - was: Blocked by the macro's coherence rule and will not compile: DeriveRelation cannot disambiguate a has_many pointing at the same Entity as the inverse belongs_to, so this is not a viable alternative even if it reads as the more uniform shape.
  - now: Compiles on SeaORM 2.0 when the two sides name each other through `relation_reverse` or the has_many names the belongs_to through `via_rel`. On 1.x declare only the belongs_to.
- `option.the-self-referential-entity-declares-the-belongs.why`
  - was: Mechanically possible but produces worse ergonomics: every caller that wants to traverse the relation has to spell out the join inline at the call site, adding repetitive boilerplate for what the impl Related block expresses once.
  - now: Mechanically possible but produces worse ergonomics: every caller that wants to traverse the relation has to spell out the join inline at the call site, adding repetitive boilerplate for what the loader methods or a `Linked` struct express once.

### CSHARP-TESTING-AAA-STRUCTURE-1

- `qualifies`
  - was: Test methods are organized into three named sections: // Arrange (set up objects and state), // Act (invoke the behavior under test, with exactly one call), and // Assert (verify the outcome, with one logical assertion or one Assert per behavior).
  - now: Test methods are organized into three steps in this order: Arrange (set up objects and state), Act (invoke the behavior under test, with exactly one call) and Assert (verify one outcome, with one or more assertions). Comments that name the steps are optional.
- `qualifies`
  - was: Tests that naturally share Act inputs should use [Theory] + [InlineData] rather than loops or multiple Assert calls. Test methods are organized into three named sections: // Arrange (set up objects and state), // Act (invoke the behavior under test, with exactly one call), and // Assert (verify the outcome, with one logical assertion or one Assert per behavior).
  - now: Tests that naturally share Act inputs should use [Theory] + [InlineData] rather than loops. Test methods are organized into three steps in this order: Arrange (set up objects and state), Act (invoke the behavior under test, with exactly one call) and Assert (verify one outcome, with one or more assertions). Comments that name the steps are optional.
- `qualifies`
  - was: Tests that naturally share Act inputs should use [Theory] + [InlineData] rather than loops or multiple Assert calls.
  - now: Tests that naturally share Act inputs should use [Theory] + [InlineData] rather than loops.
- `title`
  - was: Every test body follows Arrange-Act-Assert structure with one Act and one Assert per test
  - now: Every test body follows Arrange-Act-Assert structure with one Act per test and assertions on one outcome
- `decision.why`
  - was: The Arrange-Act-Assert (AAA) pattern is the industry standard for C# unit-test structure, mandated by Microsoft's official best-practices documentation.
  - now: The Arrange-Act-Assert (AAA) pattern is a common structure for unit tests and Microsoft's best-practices documentation recommends it.
- `option.aaa-one-act-one-assert.label`
  - was: // Arrange / // Act / // Assert comments, single Act call, single logical assertion
  - now: Arrange and Act and Assert kept apart, single Act call, assertions on one outcome
- `option.aaa-one-act-one-assert.directive`
  - was: Every test method body is divided into three regions with // Arrange, // Act and // Assert comments.
  - now: Every test method body keeps the three steps Arrange, Act and Assert apart and in this order. Comments that name them are optional. An assertion that runs the action itself, such as Assert.Throws, may hold the Act. Several assertions on the same outcome are fine.
- `option.aaa-one-act-one-assert.remediation`
  - was: Restructure the test into three labeled sections: // Arrange (set up the system under test and its stubs), // Act (exactly one call that invokes the behavior under test) and // Assert (one logical assertion on the result).
  - now: Restructure the test into three separate steps: Arrange (set up the system under test and its stubs), Act (exactly one call that invokes the behavior under test) and Assert (check the one outcome).
- `option.aaa-one-act-one-assert.why`
  - was: Mandated by Microsoft's official unit-testing best-practices documentation with explicit before/after examples.
  - now: Recommended by Microsoft's unit-testing best-practices documentation, which shows it in its examples.
- `option.multi-act-per-test.label`
  - was: multiple Act calls in a single test, multiple Assert blocks
  - now: multiple Act calls in a single test, each with its own assertions

### CSHARP-TESTING-DETERMINISTIC-NO-FLAKY-1

- `qualifies`
  - was: Non-determinism sources are forbidden in unit tests: Thread.Sleep, DateTime.Now/UtcNow (inject IDateTimeProvider), Random without a seeded value, shared static fields mutated by multiple tests, real file system paths and environment variables read directly. xUnit creates a new test class instance per test, which prevents shared mutable instance state; static mutable state must be avoided.
  - now: Non-determinism sources are forbidden in unit tests: Thread.Sleep, DateTime.Now/UtcNow (inject TimeProvider), Random without a seeded value, shared static fields mutated by multiple tests, real file system paths and environment variables read directly. xUnit creates a new test class instance per test, which prevents shared mutable instance state; static mutable state must be avoided.
- `decision.why`
  - was: The test always returns the same result if you don't change anything in between runs.' The most common sources of non-determinism in C# unit tests are: (1) DateTime.Now (the fix is a seam interface such as IDateTimeProvider, stubbed in tests); (2) Thread.Sleep for timing (the fix is a virtual clock or an interface);
  - now: The test always returns the same result if you don't change anything in between runs.' The most common sources of non-determinism in C# unit tests are: (1) DateTime.Now (the fix is an injected TimeProvider, replaced by a FakeTimeProvider in tests); (2) Thread.Sleep for timing (the fix is a clock that the test moves forward);
- `option.deterministic-by-design.directive`
  - was: DateTime.Now and DateTime.UtcNow are never read directly in production code that is unit-tested; instead, inject IClock or IDateTimeProvider and stub it in tests.
  - now: DateTime.Now and DateTime.UtcNow are never read directly in production code that is unit-tested; instead, inject TimeProvider (part of .NET 8 and later) and pass a FakeTimeProvider in tests. An own IClock or IDateTimeProvider also passes.
- `option.deterministic-by-design.directive`
  - was: Thread.Sleep and Task.Delay are never used inside unit tests; if timing behavior must be tested, use a virtual timer abstraction.
  - now: Thread.Sleep and Task.Delay are never used inside unit tests; if timing behavior must be tested, advance a FakeTimeProvider.
- `option.deterministic-by-design.directive`
  - now: A web application factory that integration tests share, through an xUnit fixture or MSTest ClassInitialize, is no fault.
- `option.deterministic-by-design.remediation`
  - was: Replace direct DateTime.Now/UtcNow reads in the production code under test with an injected IClock or IDateTimeProvider that the test stubs to a fixed value, and remove any Thread.Sleep or Task.Delay used to wait for an async side effect in the test.
  - now: Replace direct DateTime.Now/UtcNow reads in the production code under test with an injected TimeProvider that the test replaces with a FakeTimeProvider, and remove any Thread.Sleep or Task.Delay used to wait for an async side effect in the test.
- `option.shared-static-state.directive`
  - was: Static fields hold expensive objects (DbContext, HTTP clients) that are initialized once and reused by all tests in the file.
  - now: Static fields hold objects (DbContext, HTTP clients) that are initialized once and reused by all unit tests in the file while the tests change their state.
- `sources.url`
  - now: https://learn.microsoft.com/en-us/dotnet/core/extensions/timeprovider-testing
- `sources.title`
  - now: Testing with FakeTimeProvider: .NET | Microsoft Learn

### CSHARP-TESTING-INTEGRATION-WEBAPPLICATIONFACTORY-1

- `decision.why`
  - was: The correct .NET mechanism for this is WebApplicationFactory<TProgram>, which boots the application without network I/O (no open ports) using an in-process TestServer. The factory is extended via ConfigureWebHost to replace production databases with in-memory or SQLite equivalents, swap out external HTTP clients with stubs, and set the environment to 'Development' or 'Testing'.
  - now: The correct .NET mechanism for this is WebApplicationFactory<TProgram>, which by default boots the application without network I/O (no open ports) using an in-process TestServer. The factory is extended via ConfigureWebHost to point the app at a test database, swap out external HTTP clients with stubs, and set the environment to 'Development' or 'Testing'.
- `option.webapplicationfactory-in-process.directive`
  - was: In ConfigureWebHost, call builder.ConfigureServices to remove the production DbContext registration and add an in-memory or SQLite equivalent, replace external HttpClient registrations with stub handlers and call builder.UseEnvironment("Development").
  - now: In ConfigureWebHost, call builder.ConfigureServices to remove the production DbContext registration (RemoveDbContext in EF Core 11) and add a test database (a throwaway one on the same engine as production where possible, else SQLite, not the EF Core in-memory provider and never the production database itself), replace external HttpClient registrations with stub handlers and call builder.UseEnvironment("Development").
- `option.webapplicationfactory-in-process.remediation`
  - was: Create a custom WebApplicationFactory subclass for the app's Program type, and in ConfigureWebHost remove the production DbContext/HttpClient registrations and replace them with an in-memory or stub equivalent.
  - now: Create a custom WebApplicationFactory subclass for the app's Program type, and in ConfigureWebHost remove the production DbContext/HttpClient registrations and replace them with a test database and stubs.
- `option.no-integration-tests.why`
  - was: Microsoft's documentation explicitly states that integration tests should complement unit tests, not be skipped.
  - now: Microsoft's documentation advises integration tests for the most important infrastructure scenarios.
- `sources.url`
  - now: https://learn.microsoft.com/en-us/ef/core/testing/choosing-a-testing-strategy
- `sources.title`
  - now: Choosing a testing strategy: EF Core (test against the real database engine, avoid the in-memory provider) | Microsoft Learn

### RUST-NO-UNWRAP-1

- `qualifies`
  - was: Mechanical, enforced by clippy: set `clippy::unwrap_used = "deny"` under [workspace.lints.clippy] and run `cargo clippy -D warnings` as a required CI gate.
  - now: Mechanical, enforced by clippy: set `clippy::unwrap_used = "deny"` under [workspace.lints.clippy], set `workspace = true` under [lints] in every member crate and run `CARGO_BUILD_WARNINGS=deny cargo clippy` as a required CI gate (`cargo clippy -- -Dwarnings` before Cargo 1.97).
- `qualifies`
  - was: Conformance holds when the clippy gate is green; it fails the moment any non-test `unwrap()` compiles.
  - now: Conformance holds when every member crate inherits the workspace lints and the clippy gate is green; it fails the moment any non-test `unwrap()` compiles.
- `sources.url`
  - now: https://doc.rust-lang.org/cargo/reference/workspaces.html#the-lints-table
- `sources.title`
  - now: The Cargo Book: Workspaces: the lints table (a member inherits with workspace = true)
- `decision.why`
  - was: A panic in long-running or server code is a crash and a denial-of-service vector, not a recoverable error, so a stray unwrap() turns an expected failure (a missing row, a parse error, a closed socket) into a process abort under load.
  - now: A panic in long-running or server code is a crash and a denial-of-service vector, not a recoverable error, so a stray unwrap() turns an expected failure (a missing row, a parse error, a closed socket) into a lost request or task under load.
- `option.deny-unwrap-used-workspace-wide-via-clippy-lint.directive`
  - was: The clippy lint unwrap_used is set to deny under [workspace.lints.clippy], so any .unwrap() in non-test code fails the build.
  - now: The clippy lint unwrap_used is set to deny under [workspace.lints.clippy] and every member crate sets `workspace = true` under [lints] or repeats the lint in its own [lints.clippy] table, so any .unwrap() in non-test code fails the build.
- `option.deny-unwrap-used-workspace-wide-via-clippy-lint.directive`
  - was: A cargo clippy -D warnings gate enforces it in CI so a feature branch cannot reintroduce an unwrap without failing the merge.
  - now: A clippy run enforces it in CI so a feature branch cannot reintroduce an unwrap without failing the merge.
- `option.deny-unwrap-used-workspace-wide-via-clippy-lint.remediation`
  - was: Set clippy's unwrap_used lint to deny under [workspace.lints.clippy], and replace the .unwrap() call in non-test code with proper error propagation (the ? operator or an explicit match/if-let).
  - now: Set clippy's unwrap_used lint to deny under [workspace.lints.clippy], set `workspace = true` under [lints] in every member crate, and replace the .unwrap() call in non-test code with proper error propagation (the ? operator or an explicit match/if-let).
- `option.set-unwrap-used-to-warn-surfacing-without-blocki.directive`
  - was: The unwrap_used lint is set to warn rather than deny, so occurrences appear in clippy output but do not fail the build; the team is trusted to clean them up.
  - now: The unwrap_used lint is set to warn rather than deny and CI does not deny warnings, so occurrences appear in clippy output but do not fail the build; the team is trusted to clean them up.

### RUST-AXUM-STATE-SHARED-DEPS-1

- `option.use-state-for-shared-dependencies.directive`
  - was: Global static variables or lazy_static initialization is not used for application dependencies.
  - now: Global static variables (`LazyLock`, `OnceLock`, once_cell or lazy_static) are not used for application dependencies.
- `option.use-state-for-shared-dependencies.remediation`
  - was: Move the dependency out of a global static (lazy_static, once_cell or manual startup init) and into a struct wrapped in Axum State, registered on the router, with handlers receiving it as an extractor argument.
  - now: Move the dependency out of a global static (`LazyLock`, `OnceLock`, once_cell, lazy_static or manual startup init) and into a struct wrapped in Axum State, registered on the router, with handlers receiving it as an extractor argument.
- `option.use-global-statics-for-dependencies.directive`
  - was: Application dependencies are initialized in global static variables (using lazy_static, once_cell or manual initialization on startup) and handlers access them directly from the global scope.
  - now: Application dependencies are initialized in global static variables (using `LazyLock`, `OnceLock`, once_cell, lazy_static or manual initialization on startup) and handlers access them directly from the global scope.

### RUST-DOMAIN-1

- `option.single-domain-crate-modules-by-bounded-context.why`
  - was: The strongest fit at small/medium scale (tens of entities) where no hard bounded-context seam has emerged; its trade-off is that the compiler does not enforce the context boundaries, so they hold by convention rather than by build structure.
  - now: The strongest fit at small/medium scale (tens of entities) where no hard bounded-context seam has emerged; its trade-off is that the compiler enforces only item privacy between the contexts: any context may use what another one makes visible in the crate, so the direction of dependencies holds by convention.

### RUST-DOMAIN-4

- `decision.why`
  - was: Using anyhow everywhere loses typed failure information at boundaries; callers cannot match on specific failure modes and the type system stops helping with error handling, which is exactly the guarantee thiserror-per-layer gives back.
  - now: Using anyhow everywhere loses typed failure information at boundaries; callers can only downcast to a type they guess and the type system stops helping with error handling, which is exactly the guarantee thiserror-per-layer gives back.
- `option.every-layer-uses-anyhow-for-its-error-type-rathe.why`
  - was: Loses typed failure information at boundaries: callers cannot match on specific failure modes, the type system stops helping with error handling, and every error becomes a type-erased trace that requires string inspection rather than exhaustive match.
  - now: Loses typed failure information at boundaries: callers can only downcast to a type they guess, the type system stops helping with error handling, and every error becomes a type-erased value that no exhaustive match can cover.

### RUST-DOMAIN-5

- `decision.why`
  - was: Going sync-first and using block_on at the layer boundaries fights the ecosystem at every layer, produces measurable perf regressions, and creates the runtime-pinning bugs that block_on-inside-an-async-context is famous for.
  - now: Going sync-first and using block_on at the layer boundaries fights the ecosystem at every layer, produces measurable perf regressions, and panics as soon as Tokio's block_on is called inside an async context.
- `option.async-all-the-way-down.directive`
  - now: A repo trait that is used as `dyn` needs the async-trait macro or methods that return a boxed future.
- `option.the-project-s-i-o-functions-repo-traits-service.why`
  - was: Fights the ecosystem at every layer: block_on inside an async context produces the runtime-pinning bugs the rule exists to prevent, and the sync wrappers add measurable perf regressions while providing no structural benefit over the async-native shape the I/O libraries already offer.
  - now: Fights the ecosystem at every layer: Tokio's block_on panics when it is called inside an async context, and the sync wrappers add measurable perf regressions while providing no structural benefit over the async-native shape the I/O libraries already offer.

## Wave 3

### RUST-SEAORM-RAW-SQL-ESCAPE-1

- `decision.why`
  - now: A field of type Option is the exception: it becomes None, so keep fields that are never null out of an Option.
- `option.typed-domain-projection-at-boundary.directive`
  - was: When a repository method's query cannot be expressed through the SeaORM typed query builder (for example JSON-path extraction, conditional aggregates, window functions or correlated subqueries the typed API cannot chain), the implementation may use the raw-statement escape hatch only when the result is parsed into a typed domain projection struct that derives the SeaORM result-mapping trait.
  - now: When a repository method's query cannot be expressed through the SeaORM typed query builder (for example vendor syntax with no builder method; SeaORM 2.0 can build window functions, CASE, JSON operators and subqueries, but raw SQL for them is no fault), the implementation may use the raw-statement escape hatch only when the result is parsed into a typed domain projection struct that derives the SeaORM result-mapping trait. Bind every value, with SeaORM's `raw_sql!` macro or in the value list of `Statement::from_sql_and_values`; never format one into the text.

### RUST-ENTITIES-4

- `decision.why`
  - was: Declaring them does not itself create or enforce a database-level foreign-key constraint; that enforcement comes only from a REFERENCES constraint defined in the migration/schema.
  - now: Declaring them does not by itself create a database-level foreign-key constraint when migrations own the schema. When SeaORM creates the schema from the entities (2.0 entity-first), it creates the foreign keys from these relations, unless the relation says `skip_fk`.
- `decision.why`
  - was: For relations that need an intermediate/junction entity to express (many-to-many, or any multi-hop relation that a direct belongs_to/has_many pair can't reach in one step), SeaORM's Linked trait (impl Linked for a struct describing the hop sequence through the intermediate entity) is the mechanism, distinct from the direct Related derive this rule otherwise describes.
  - now: A many-to-many relation uses `Related` with `via` for the junction table, in the 2.0 format `has_many` plus `via` on the model field. SeaORM's Linked trait is for chains of more hops.
- `option.fk-relations-declared-on-both-sides.directive`
  - now: Two exceptions: audit foreign keys (RUST-ENTITIES-10) and self references (RUST-ENTITIES-9).
- `option.foreign-key-relations-are-declared-only-on-the-c.directive`
  - was: foreign-key relations are declared only on the child side (belongs_to) and not on the parent side, so the FK graph in the entities crate is one-directional
  - now: foreign-key relations are declared only on the child side (belongs_to) and not on the parent side, so the FK graph in the entities crate is one-directional. Audit foreign keys and self references do not count.

### RUST-ENTITIES-12

- `option.postgres-pgenum-columns-map-to-typed-rust-enums.directive`
  - was: Columns backed by a Postgres pgEnum are typed as a Rust enum with DeriveActiveEnum, with explicit rs_type, db_type, enum_name and a string_value per variant.
  - now: Columns backed by a Postgres pgEnum are typed as a Rust enum with DeriveActiveEnum, with a `db_type` of Enum, the `enum_name` of the Postgres type and a `string_value` per variant or a `rename_all` rule that gives exactly the values of the Postgres type (`rs_type` is optional on 2.0).
- `option.postgres-pgenum-columns-map-to-typed-rust-enums.remediation`
  - was: Change the column's Rust type from a plain String to a typed enum deriving DeriveActiveEnum, with explicit rs_type, db_type, enum_name and a string_value per variant matching the Postgres pgEnum.
  - now: Change the column's Rust type from a plain String to a typed enum deriving DeriveActiveEnum, with a `db_type` of Enum, the `enum_name` and a `string_value` per variant or a `rename_all` rule that matches the Postgres pgEnum.
- `option.every-pgenum-lives-in-a-shared-enums-module-from.why`
  - was: Premature extraction: most pgEnums have one consuming entity for most of their lifetime, and the shared module adds an indirection that pays back only once a second consumer actually appears; extracting eagerly means the indirection cost is paid every day for enums that never gain a second consumer.
  - now: Premature extraction for hand-written entities (the generator's own `sea_orm_active_enums.rs` is fine): most pgEnums have one consuming entity for most of their lifetime, and the shared module adds an indirection that pays back only once a second consumer actually appears; extracting eagerly means the indirection cost is paid every day for enums that never gain a second consumer.

### RUST-ENTITIES-3

- `option.one-file-per-entity-under-entities-named-for-the.directive`
  - was: No prelude module that re-exports many entities under one name, no grouping by domain concept inside the crate.
  - now: No grouping by domain concept inside the crate. The `prelude.rs`, `mod.rs` and `sea_orm_active_enums.rs` files that the generator writes belong to this layout.
- `option.one-file-per-entity-under-entities-named-for-the.remediation`
  - was: Move the entity out of a domain-concept subdirectory, a prelude re-export module or a file with multiple inlined entities and into its own file directly under entities/, named for its table. Verify by confirming the entities crate has one file per entity at a flat path, with no grouping subdirectory or prelude re-export in between.
  - now: Move the entity out of a domain-concept subdirectory or a file with multiple inlined entities and into its own file directly under entities/, named for its table. Verify by confirming the entities crate has one file per entity at a flat path, with no grouping subdirectory in between.

### RUST-ENTITIES-6

- `option.module-level-doc-comment-citing-the-schema-source.directive`
  - now: Two exceptions: in the SeaORM 2.0 entity-first workflow the entity is the source and needs no citation; files with the `@generated by sea-orm-codegen` header come from the database and are exempt while nobody edits them by hand.
- `option.entity-files-carry-no-citation-of-the-source-of.directive`
  - was: entity files carry no citation of the source-of-truth schema location, and the authority that defines the columns must be reverse-engineered when needed
  - now: hand-written entity files whose columns come from a migration carry no citation of the source-of-truth schema location, and the authority that defines the columns must be reverse-engineered when needed

### RUST-TESTING-1

- `decision.why`
  - was: A separate unit-test file (e.g., src/foo_test.rs) is possible but loses access to private items without extra indirection and diverges from the language-wide convention the entire ecosystem expects.
  - now: A separate unit-test file (e.g., src/foo_test.rs) is possible and keeps access to private items when the module under test declares it with `#[cfg(test)] mod tests;`, as tokio and sea-query do. The Rust Book shows the inline form.
- `option.cfg-test-mod-tests-inline-in-source-file.directive`
  - now: A separate file that the module under test declares with `#[cfg(test)] mod tests;` is fine too. Unit tests do not go into the top-level tests/ directory, where private items are out of reach.
- `option.cfg-test-mod-tests-inline-in-source-file.remediation`
  - was: Move the unit test into a #[cfg(test)] mod tests block at the bottom of the same source file as the code under test, using `use super::*;` to bring the production items into scope, out of a separate file or the top-level tests/ directory.
  - now: Move the unit test into a #[cfg(test)] mod tests block at the bottom of the same source file as the code under test, using `use super::*;` to bring the production items into scope, out of the top-level tests/ directory.
- `option.separate-unit-test-file-in-src.why`
  - was: Loses direct access to private items without extra indirection: a separate file cannot use 'use super::*;' to reach non-pub items the way an inline module can, which either forces all tested items to be pub or adds a re-export layer that pollutes the production API surface.
  - now: Fine when the module under test declares the file as its child, because `use super::*;` then reaches private items as in an inline module. If the crate root declares the file, private items are out of reach, which either forces all tested items to be pub or adds a re-export layer that pollutes the production API surface.

### RUST-TESTING-2

- `decision.why`
  - was: Binary crates (src/main.rs only, no src/lib.rs) cannot have integration tests under this convention: core logic must live in a library crate.
  - now: Binary crates (src/main.rs only, no src/lib.rs) cannot give functions to a test in tests/, so logic that a test calls directly must live in a library crate. A test can still run the built program through `CARGO_BIN_EXE_<name>`.
- `option.tests-dir-each-file-separate-crate.directive`
  - was: Core logic that must be integration-tested lives in src/lib.rs, not src/main.rs only.
  - now: Core logic that a test calls directly lives in src/lib.rs, not src/main.rs only. A test of a command line program may run the binary.
- `option.tests-dir-each-file-separate-crate.remediation`
  - was: Verify by confirming the test only calls the library's public API and compiles as an independent test binary.
  - now: Verify by confirming the test only calls the library's public API or runs the package's binary and compiles as an independent test binary.

### RUST-TESTING-5

- `decision.why`
  - was: Rust's ownership and type system make monkey-patching and global-function replacement impossible at runtime; the only idiomatic substitution point is a trait. A function or struct that depends on a concrete type (e.g., a specific database client or HTTP client struct) cannot be tested in isolation without spinning up that concrete dependency.
  - now: Rust's ownership and type system make monkey-patching and global-function replacement impossible at runtime; the usual substitution point is a trait; mock libraries can also swap in a mocked struct or module in test builds. A function or struct that depends on a concrete type (e.g., a specific database client or HTTP client struct) can be tested in isolation only when a mock library replaces that type in test builds.
- `option.mock-at-trait-boundaries-inject-via-generic-or-dyn.directive`
  - now: A mock library that swaps a concrete type or module only under cfg(test), such as mockall_double, is fine too.
- `option.mock-at-trait-boundaries-inject-via-generic-or-dyn.remediation`
  - was: Verify by confirming the production code's dependency is expressed as a trait bound or trait object, not a concrete type swapped at compile time.
  - now: Verify by confirming the production code's dependency is expressed as a trait bound or trait object, or that a mock library swaps the concrete type only under cfg(test).
- `option.mock-at-trait-boundaries-inject-via-generic-or-dyn.why`
  - was: The only idiomatic Rust substitution point at the type level is a trait. This is the pattern the ecosystem converges on (mockall, double, faux, and hand-written doubles all assume trait boundaries).
  - now: A trait is the usual substitution point, and mockall, double and hand-written doubles support it. mockall and faux also mock a concrete struct for tests only (mockall, double, faux, and hand-written doubles all assume trait boundaries).

### RUST-TESTING-6

- `sources.url`
  - was: https://nexte.st/book/how-it-works.html https://nexte.st/book/retries.html
  - now: https://nexte.st/docs/design/how-it-works/ https://nexte.st/docs/features/retries/
- `decision.why`
  - was: The Rust Book (Ch 11.2) explicitly warns that tests sharing state must be run with --test-threads=1 and treats independence as the default requirement for parallel safety.
  - now: The Rust Book (Ch 11.2) says that tests running in parallel must not share state and names two solutions: separate the state or run the tests one at a time with --test-threads=1.
- `decision.why`
  - was: Uncontrolled random (rand::random(), OsRng) produces different values on every run; the correct pattern is to accept a seed or an Rng impl in the function under test.
  - now: Uncontrolled random (rand::random(), SysRng, which was OsRng before rand 0.10) produces different values on every run; the correct pattern is to accept a seed or an Rng impl in the function under test.
- `option.deterministic-no-global-state-no-wall-clock-no-unseeded-random.directive`
  - was: Concretely: (1) Do not read or write any static mutable variable (static Mutex, OnceLock with side effects, etc.) unless the test initializes and tears it down atomically. (2) Do not call std::env::set_var; if an env var is required, read it with std::env::var in the function under test and inject the value in tests.
  - now: Concretely: (1) Do not read or write any static mutable variable (static Mutex, OnceLock with side effects, etc.) unless the test initializes and tears it down atomically, or the tests that share a resource that cannot be split run one at a time because the project's own test command or CI sets --test-threads=1. (2) Do not call std::env::set_var in tests that share a process (it is unsafe to call since edition 2024). Under cargo-nextest each test has its own process and the call is accepted at the start of a test. If an env var is required, read it with std::env::var in the function under test and inject the value in tests.
- `option.sequential-tests-with-global-state.violates`
  - was: true
  - now: (taken out)
- `option.sequential-tests-with-global-state.label`
  - was: Allow global state; run tests sequentially (--test-threads=1)
  - now: Run tests that share one resource sequentially (--test-threads=1)
- `option.sequential-tests-with-global-state.directive`
  - was: Tests may share global mutable state; the test suite is run with --test-threads=1 to prevent concurrency issues.
  - now: Tests that share a resource that cannot be split run with --test-threads=1, and the project's own test command or CI sets the flag. Each test still puts the resource into a known state first, because the flag does not fix the order. All other tests keep their state to themselves.

### RUST-DIOXUS-3

- `title`
  - was: Local component state is a Signal, read via call or read, written via set or with_mut
  - now: Local component state is a Signal, read via call or read, written via set, write, with_mut or an operator such as +=
- `option.local-component-state-is-a-signal-read-via-call.directive`
  - was: Replacing a value uses the set method; in-place mutation of a contained collection uses with_mut.
  - now: Replacing a value uses the set method; in-place mutation uses with_mut, `write()` or an operator such as `count += 1`. Nested state can live in a store (`use_store`).
- `option.local-component-state-is-a-signal-read-via-call.remediation`
  - was: Replace the legacy hook-based state, the lock-protected shared state in props or the manually-incremented dummy signal with the framework's signal primitive, reading it via call/read and writing via set/with_mut.
  - now: Replace the legacy hook-based state, the lock-protected shared state in props or the manually-incremented dummy signal with the framework's signal primitive, reading it via call/read and writing via set, write, with_mut or an operator.
- `option.local-component-state-uses-the-legacy-hook-based.why`
  - was: Deprecated or removed in 0.7-era code: the APIs produce subtly different change-tracking behavior, the framework no longer maintains their error messages, and an AI agent must not introduce them because they may fail silently on framework upgrade.
  - now: Deprecated or removed in 0.7-era code: the APIs produce subtly different change-tracking behavior, the framework no longer maintains their error messages, and an AI agent must not introduce them because they no longer exist in 0.7 and the code does not compile.
- `sources.url`
  - was: https://dioxuslabs.com/learn/0.6/essentials/state/
  - now: https://dioxuslabs.com/learn/0.7/essentials/basics/signals/

### RUST-DIOXUS-6

- `option.async-ui-data-goes-through-the-resource-hook.directive`
  - was: Data that the UI displays (a profile fetched from the server, a list rendered after a query) is acquired through the framework's resource hook.
  - now: Data that the UI displays (a profile fetched from the server, a list rendered after a query) is acquired through one of the framework's data hooks: `use_resource`, or `use_loader` and `use_server_future` when the data must be in the server-rendered HTML.
- `option.async-ui-data-goes-through-the-resource-hook.directive`
  - was: The result is a three-state value (loading, success, failure) that the UI matches on directly. Fire-and-forget work that has no UI consumer (analytics, audit log entry, send-and-forget mutation) uses the spawn primitive.
  - now: `use_resource` gives an Option: None while it loads, then the value of the future. Failure shows only if the future returns a Result. Fire-and-forget work that has no UI consumer (analytics, audit log entry) uses the spawn primitive. A mutation whose pending state or error the UI shows uses `use_action`.
- `option.async-ui-data-goes-through-the-resource-hook.remediation`
  - was: Move the UI data fetch currently done as a manual effect with hand-written loading/error signals (or directly in the component body) into the framework's resource hook, which tracks its own loading/error/success state automatically.
  - now: Move the UI data fetch currently done as a manual effect with hand-written loading/error signals (or directly in the component body) into one of the framework's data hooks, which track the loading state automatically.
- `sources.url`
  - was: https://dioxuslabs.com/learn/0.6/essentials/async/ https://dioxuslabs.com/learn/0.6/reference/use_resource
  - now: https://dioxuslabs.com/learn/0.7/essentials/basics/async/ https://dioxuslabs.com/learn/0.7/essentials/basics/resources/

### RUST-DIOXUS-4

- `decision.why`
  - was: Holding cross-tree state in global statics inside a thread-safe wrapper works across threads but bypasses the framework's subscription system entirely, which forces manual re-render plumbing at every read site.
  - now: Holding cross-tree state in a hand-made global static inside a thread-safe wrapper (not the framework's `GlobalSignal`, which is tracked) works across threads but bypasses the framework's subscription system entirely, which forces manual re-render plumbing at every read site.
- `option.cross-tree-state-lives-in-named-per-concern-contexts.directive`
  - was: A single mega-context that holds every concern at once is forbidden because it forces every reader to re-render on every change, regardless of which concern actually moved.
  - now: A single mega-context behind one signal is forbidden because every reader re-renders on every change. A store (0.7) and a struct of separate signals track each field, so they do not have that fault. A `GlobalSignal` is accepted for state that is truly app-wide.
- `option.cross-tree-state-lives-in-named-per-concern-contexts.remediation`
  - was: Move the cross-tree state out of a global static, a single super-context struct or manually-threaded props and into its own named context (for example AuthContext, ModalStackContext) provided at or near the app root.
  - now: Move the cross-tree state out of a hand-made global static, a super-context behind one signal or manually-threaded props and into its own named context (for example AuthContext, ModalStackContext) provided at or near the app root.
- `option.every-cross-tree-concern-lives-on-a-single-super.directive`
  - was: every cross-tree concern lives on a single super-context struct that components read by field, rather than each concern getting its own named context
  - now: every cross-tree concern lives in one super-context struct behind a single signal that components read by field, rather than each concern getting its own named context
- `option.every-cross-tree-concern-lives-on-a-single-super.why`
  - was: Forces every component that reads any field to re-render on every change to any field in the super-context, regardless of which concern actually moved; the render scope explodes as the super-context grows, and two orthogonal concerns (auth and modal state, for instance) cannot be tested or evolved independently.
  - now: If the struct sits behind one signal, every component that reads any field re-renders on every change to any field; the render scope explodes as the super-context grows, and two orthogonal concerns (auth and modal state, for instance) cannot be tested or evolved independently.
- `sources.url`
  - was: https://dioxuslabs.com/learn/0.6/reference/context
  - now: https://dioxuslabs.com/learn/0.7/essentials/basics/context/

### RUST-DIOXUS-9

- `decision.why`
  - was: Framework server functions (the `#[server]` macro) generate the client and server sides from one definition, keep a single source of truth per operation, and resolve in-process during server-side rendering and over the network during hydration: a natural fit when the UI and server ship together as one fullstack unit.
  - now: Framework server functions (the `#[server]` macro and, since 0.7, `#[get]`, `#[post]` and the other method macros) generate the client and server sides from one definition, keep a single source of truth per operation, and resolve in-process during server-side rendering and over the network during hydration: a natural fit when the UI and server ship together as one fullstack unit.
- `option.server-to-client-calls-use-server-functions-not.directive`
  - was: When the UI needs data or actions from the server, the framework's server-function macro (`#[server]`) is used to declare them.
  - now: When the UI needs data or actions from the server, a framework server-function macro is used to declare them (`#[server]`, or since 0.7 `#[get]`, `#[post]`, `#[put]`, `#[patch]` or `#[delete]` with a fixed path). `#[get]` is only for reading, and no secret goes into its path or query.
- `option.server-to-client-calls-use-server-functions-not.remediation`
  - was: Replace the hand-rolled REST call, the typed RPC layer or the graph-query fetch with a function declared using the framework's #[server] macro, so the client-side call and server-side handler are generated from a single function definition.
  - now: Replace the hand-rolled REST call, the typed RPC layer or the graph-query fetch with a function declared using a framework server-function macro (#[server] or a method macro such as #[get]), so the client-side call and server-side handler are generated from a single function definition.
- `option.server-to-client-calls-go-through-a-typed-rpc-la.remediation`
  - was: Verify by confirming the UI calls the server through the RPC client's generated stub, not the #[server] macro or a hand-rolled HTTP client.
  - now: Verify by confirming the UI calls the server through the RPC client's generated stub, not a framework server-function macro or a hand-rolled HTTP client.
- `sources.url`
  - was: https://dioxuslabs.com/learn/0.6/guides/fullstack/server_functions
  - now: https://dioxuslabs.com/learn/0.7/essentials/fullstack/server_functions/

### RUST-DIOXUS-7

- `title`
  - was: Event handlers are move closures in templates; callback props use the framework EventHandler type
  - now: Event handlers are move closures in templates; callback props use the framework EventHandler or Callback type
- `decision.why`
  - was: Using a boxed function-trait object as the callback prop type breaks the equality derive on the props struct, and component diffing degrades to always-re-render every time the parent updates.
  - now: Using a boxed function-trait object as the callback prop type breaks the equality derive on the props struct, so the code does not compile.
- `option.event-handlers-are-move-closures-in-templates.directive`
  - was: Bare function-trait closures, boxed function-trait objects and bare function pointers in props are forbidden because they break the prop derives that the diffing pipeline depends on.
  - now: `Callback<Args, Ret>` is the same type with a return value and is accepted. Bare function-trait closures and boxed function-trait objects in props are forbidden because they have no PartialEq and the derive fails. A bare function pointer compiles, but it captures no state and comparing it is unreliable.
- `option.event-handlers-are-move-closures-in-templates.remediation`
  - was: Verify by confirming the callback prop's type signature uses EventHandler and the component compiles without a separate handler-registration table.
  - now: Verify by confirming the callback prop's type signature uses EventHandler or Callback and the component compiles without a separate handler-registration table.
- `option.callback-props-are-typed-as-a-boxed-function-tra.why`
  - was: Breaks the equality derive on the props struct: closures behind a Box of dyn Fn are not comparable, so component diffing degrades to always-re-render every time the parent updates regardless of whether the callback actually changed, producing a hidden performance regression.
  - now: Breaks the equality derive on the props struct: closures behind a Box of dyn Fn are not comparable, so the props struct does not compile with the PartialEq derive.
- `sources.url`
  - was: https://dioxuslabs.com/learn/0.6/reference/event_handlers
  - now: https://dioxuslabs.com/learn/0.7/essentials/basics/event_handlers/

### RUST-DIOXUS-5

- `decision.why`
  - was: Passing a manual dependency array to the effect hook is an anti-pattern the framework actively wants the code not to use, since the framework's auto-tracking already handles the dependency question correctly and the manual array reintroduces the forget-a-dependency bug.
  - now: Signals need no dependency list. Values that are not reactive (such as plain props) do need one. The framework offers `use_reactive` for that. A hand-kept list of signals only brings back the forget-a-dependency bug.
- `option.side-effects-run-inside-use-effect-dependencies.directive`
  - was: Dependencies are tracked automatically from the signals the closure reads; there is no manual dependency array. Data fetching does NOT belong in an effect; use the resource hook for that. Cleanup runs through the drop implementation of state captured by the closure, the same way the framework cleans up any other state when a tracked signal changes.
  - now: Dependencies are tracked automatically from the signals the closure reads; signals need no dependency list, and values that are not reactive are listed with `use_reactive`. Data fetching does NOT belong in an effect; use a data hook such as the resource hook for that. Cleanup when the component goes away runs in `use_drop`. The closure is kept between runs, so undo the work of the previous run at the start of the next one.
- `option.side-effects-run-inside-use-effect-dependencies.remediation`
  - was: Move the side effect currently running directly in the component body (or driven by a manually-maintained dependency array) into the framework's effect hook, relying on automatic dependency tracking from the signals the closure reads.
  - now: Move the side effect currently running directly in the component body (or driven by a hand-kept list of signals) into the framework's effect hook, relying on automatic dependency tracking from the signals the closure reads.
- `option.side-effects-use-the-framework-s-effect-hook-wit.directive`
  - was: side effects use the framework's effect hook with a manually maintained dependency array, rather than relying on auto-tracking from signal reads inside the closure
  - now: side effects use the framework's effect hook with a hand-kept list of signals (`use_reactive` for plain props is fine), rather than relying on auto-tracking from signal reads inside the closure

### RUST-ENTITIES-1

- `option.use-the-deriveentitymodel-macro-path.directive`
  - now: On SeaORM 2.0 add `#[sea_orm::model]` and declare relations as fields of the Model. The compact format with a Relation enum is still valid.
- `option.every-entity-is-generated-by-the-seaorm-cli-gene.why`
  - was: Works until an entity needs a hand-tuned variant; once that happens, the project has two divergent shapes and reviewers must learn which entities are generator-clean and which have been hand-edited, making future regeneration risky because it may silently overwrite deliberate customizations.
  - now: Works until an entity needs a hand-tuned variant; once that happens, the project has two divergent shapes and reviewers must learn which entities are generator-clean and which have been hand-edited, making future regeneration risky: the CLI keeps only extra derives, attributes and ActiveModelBehavior impls (behind an experimental flag).

### RUST-ENTITIES-2

- `decision.why`
  - was: The compiler then enforces the hexagonal boundary at compile time: code physically cannot JSON-encode a Model directly.
  - now: The compiler then enforces the hexagonal boundary at compile time: code cannot pass a Model value to a JSON encoder directly. `into_json()` still returns rows as JSON, so reviewers check for that.

### RUST-ENTITIES-5

- `option.entities-without-hooks-omit-the-activemodelbehav.why`
  - was: Contradicts SeaORM's official entity-format guidance, which explicitly directs entity authors not to delete the impl block even when it is empty: omitting it may cause compilation issues on future framework versions that expect the impl to be present.
  - now: Contradicts SeaORM's official entity-format guidance, which explicitly directs entity authors not to delete the impl block even when it is empty: omitting it does not compile, because the Entity trait requires the impl. The `DeriveActiveModelBehavior` derive counts as the impl.

### RUST-ENTITIES-7

- `decision.why`
  - was: For those, the constraint is enforced exclusively in the migration (raw SQL), and named in the entity's module-level doc comment so the reader knows uniqueness is enforced but not visible in the derive attributes.
  - now: For those, the constraint is enforced exclusively in the migration (`Index::create()` with `and_where` for a partial index, raw SQL for a deferrable one), and named in the entity's module-level doc comment so the reader knows uniqueness is enforced but not visible in the derive attributes.
- `decision.why`
  - was: Waiting for a future macro attribute that expresses partial or conditional uniques is not actionable today: the macro does not support it and no roadmap signal suggests it is coming.
  - now: Waiting for a future macro attribute that expresses partial or conditional uniques is not actionable today: the macro does not support it as of SeaORM 2.0.4.

### RUST-ENTITIES-10

- `decision.why`
  - was: Dropping audit FKs to plain Uuid columns loses the belongs_to relation for those columns: SeaORM's compile-time-checked traversal (find_related, joins expressed through the relation) stops working for them and any join has to be hand-written.
  - now: Dropping audit FKs to plain Uuid columns loses the belongs_to relation for those columns: joins expressed through the relation stop working for them (`find_related` already serves only the owner foreign key) and any join has to be hand-written.
- `option.the-entity-stores-its-audit-relationships-create.why`
  - was: Gives the file a diet but loses SeaORM's type-checked relation traversal (find_related, relation-driven joins) for those columns: that is a Rust-side navigation loss, not a database-enforcement loss: whether a deleted user can leave a dangling Uuid behind depends on the REFERENCES constraint (or lack of one) on that column in the migration, which is independent of whether an ORM relation is declared for it.
  - now: Gives the file a diet but loses SeaORM's type-checked relation traversal (relation-driven joins, the entity loader) for those columns: that is a Rust-side navigation loss, not a database-enforcement loss: whether a deleted user can leave a dangling Uuid behind depends on the REFERENCES constraint (or lack of one) on that column in the migration, which is independent of whether an ORM relation is declared for it.

### RUST-ENTITIES-11

- `decision.why`
  - was: Keeping only one belongs_to and storing the other role as a plain column loses SeaORM's relation-based traversal (find_related, relation-driven joins) for the second role, which is exactly the ergonomic benefit the rule exists to give to both business FKs equally.
  - now: Keeping only one belongs_to and storing the other role as a plain column loses SeaORM's relation-based traversal (relation-driven joins, the entity loader) for the second role, which is exactly the ergonomic benefit the rule exists to give to both business FKs equally.
- `option.two-or-more-business-fks-to-the-same-parent-both.directive`
  - was: Add impl Related on the principal semantic direction (the creator or initiator); secondary directions use filtered queries.
  - now: Add impl Related on the principal semantic direction (the creator or initiator); secondary directions load through the entity loader with the relation variant, for example `.with(worker::Relation::BakeryManager)`; use filtered queries on 1.x.
- `sources.url`
  - was: https://www.sea-ql.org/SeaORM/docs/advanced-query/custom-joins/
  - now: https://www.sea-ql.org/SeaORM/docs/advanced-query/custom-join-condition/

### RUST-TESTING-3

- `qualifies`
  - was: Mechanical via the non_snake_case lint (deny-by-default for all Rust function names, including #[test] functions).
  - now: Mechanical via the non_snake_case lint (warn-by-default for all Rust function names, including #[test] functions, so it gates a merge only where warnings are denied).
- `sources.linter`
  - was: rustc: non_snake_case (deny by default)
  - now: rustc: non_snake_case (warn by default)
- `decision.why`
  - was: Rust enforces snake_case for function names via the built-in non_snake_case lint (deny by default), so camelCase or PascalCase test names fail the compiler without a local #[allow].
  - now: Rust enforces snake_case for function names via the built-in non_snake_case lint (warn by default), so camelCase or PascalCase test names give a warning and fail the build only where warnings are denied.
- `decision.why`
  - was: The 'it_' and 'should_' prefixes popular in BDD-style frameworks are used by some Rust teams but are not canonically endorsed by The Rust Book; they are acceptable but not the adopted default here.
  - now: The 'it_' and 'should_' prefixes popular in BDD-style frameworks are used by some Rust teams and appear in The Rust Book's own examples; they are acceptable but not the adopted default here.
- `option.snake-case-scenario-description.why`
  - was: snake_case is mechanically enforced by the compiler; scenario-description names make cargo test failure output self-documenting.
  - now: snake_case is checked by a compiler lint that warns by default; scenario-description names make cargo test failure output self-documenting.
- `option.bdd-style-it-should-prefix.why`
  - was: Readable but not endorsed by The Rust Book and adds a prefix that is redundant in a test module where every function is already known to be a test: the 'it_' or 'should_' prefix conveys information the module context already provides, making names longer without adding semantic content.
  - now: Readable and used in The Rust Book's own examples (`it_works`, `it_adds_two`), but it adds a prefix that is redundant in a test module where every function is already known to be a test: the 'it_' or 'should_' prefix conveys information the module context already provides, making names longer without adding semantic content.

### RUST-TESTING-7

- `decision.why`
  - was: A doc-test that is wrong (wrong return type, stale method name, impossible example) fails the build, meaning documentation comments that contain code are always kept in sync with the implementation. This property is unique to doc-tests: a prose comment becomes stale silently, but a doc-test comment fails the build when the code it documents changes incompatibly.
  - now: A doc-test that is wrong (wrong return type, stale method name, impossible example) fails `cargo test`, not `cargo build`, so comments that contain code stay in sync only where the doc-tests run. This property is unique to doc-tests: a prose comment becomes stale silently, but a doc-test comment fails `cargo test` when the code it documents changes incompatibly.
- `option.doc-tests-on-public-api-items.why`
  - was: Doc-tests are a first-class Rust feature that keep documentation examples synchronized with the API they document, enforced by the build.
  - now: Doc-tests are a first-class Rust feature that keep documentation examples synchronized with the API they document, enforced by `cargo test` (run `cargo test --doc` in CI if another test command is used).

### RUST-DIOXUS-8

- `decision.why`
  - was: Stable keys on iterated children are the single most common subtle bug in component-tree UIs: visually the list renders correctly without them, but reorders silently rebuild every row's children, losing focus state, scroll position and any in-progress input.
  - now: Stable keys on iterated children are the single most common subtle bug in component-tree UIs: visually the list renders correctly without them, but after a reorder focus, scroll position and any in-progress input can be lost or belong to the wrong row.
- `decision.why`
  - was: Omitting keys on lists that look stable in practice works visually until the first reorder, at which point child state vanishes silently and the cause is hard to trace after the fact, often surfacing as 'why did my input lose focus' bug reports.
  - now: Omitting keys on lists that look stable in practice works visually until the first reorder, at which point child state is lost or sits on the wrong row and the cause is hard to trace after the fact, often surfacing as 'why did my input lose focus' bug reports.
- `option.templates-use-native-control-flow-iterated-children-must-carry-a-stable-key.directive`
  - was: Without a stable key, the framework cannot diff list reorders and every row remounts, destroying child state.
  - now: Without a stable key, the framework matches rows by position, so after a reorder the state of a row can be lost or end up next to the wrong data.
- `option.lists-rendered-in-templates-omit-the-key-attribu.why`
  - was: Visually the list renders correctly without keys, but reorders silently rebuild every row's children, losing focus state, scroll position and any in-progress input; the cost of finding and fixing this after launch is significantly higher than the cost of writing the key at the time of authoring.
  - now: Visually the list renders correctly without keys, but after a reorder focus, scroll position and any in-progress input can be lost or belong to the wrong row; the cost of finding and fixing this after launch is significantly higher than the cost of writing the key at the time of authoring.
- `sources.url`
  - was: https://dioxuslabs.com/learn/0.6/reference/rsx
  - now: https://dioxuslabs.com/learn/0.7/essentials/ui/iteration/

### RUST-DIOXUS-11

- `sources.url`
  - was: https://dioxuslabs.com/learn/0.6/guides/fullstack/
  - now: https://dioxuslabs.com/learn/0.7/essentials/fullstack/

## Wave 4

### RUST-DIOXUS-2

- `decision.why`
  - was: Treat a component that declares several props inline as a low-severity style note (the signature gets long), not a defect; reserve higher severity for the struct/trait-object and untyped-bag shapes that actually break tooling and type-checking.
  - now: A component that declares several props inline is fine. Report only the struct/trait-object and untyped-bag shapes that actually break tooling and type-checking.
- `option.components-are-free-functions-returning-element.directive`
  - was: Struct-based components implementing a component trait, trait-object wrappers, the legacy Scope-bearing signature from earlier framework versions and untyped value bags as props are forbidden: these are the load-bearing constraints and the only ones a finding should treat as more than a style note.
  - now: Struct-based components implementing a component trait, trait-object wrappers, the legacy Scope-bearing signature from earlier framework versions and untyped value bags as props are forbidden: these are the load-bearing constraints and the only ones to report.
- `option.components-are-free-functions-returning-element.directive`
  - was: A dedicated Props struct is PREFERRED once a component has three or more props purely because the function signature gets long; flag its absence only as a low-severity readability suggestion, never as a correctness or performance defect.
  - now: A dedicated Props struct is an option once a component has three or more props purely because the function signature gets long; never flag its absence, because arguments are the form the component macro's own docs recommend for most components.
- `option.components-are-free-functions-returning-element.remediation`
  - was: Convert the struct-based component (or one using an untyped value bag or inline function-argument props) into a free function annotated with the component attribute that returns Element, with a dedicated Props struct deriving Props, Clone and PartialEq when it takes more than a couple of arguments. Verify by confirming the component compiles as a plain annotated function with a typed Props struct, not a struct implementing a component trait.
  - now: Convert the struct-based component (or one using an untyped value bag) into a free function annotated with the component attribute that returns Element, with typed props, as function arguments or as a dedicated Props struct. Verify by confirming the component compiles as a plain annotated function with typed props, not a struct implementing a component trait.
- `sources.url`
  - was: https://dioxuslabs.com/learn/0.6/reference/components
  - now: https://dioxuslabs.com/learn/0.7/essentials/ui/components/

### RUST-DIOXUS-12

- `decision.why`
  - was: An icon-library crate that bundles every icon from a popular set grows the binary by the size of the full set, most of which the application never uses, with no easy path to tree-shake the unused icons out.
  - now: An icon-library crate that bundles every icon from a popular set adds a dependency to keep up to date. It puts the full set in the binary only if the code looks icons up by name at runtime. A crate with one type per icon does not, because rustc removes unused code by default.
- `option.icons-render-as-inline-svg-from-static-string-constants.directive`
  - was: Runtime fetching of an icon library, icon-font web fonts and large icon-set crates that pull every icon into the binary are all forbidden.
  - now: Runtime fetching of an icon library, icon-font web fonts and crates that look icons up by name at runtime and so pull every icon into the binary are all forbidden. A crate with one type per icon is fine, because only the icons in use reach the binary.
- `option.icons-render-as-inline-svg-from-static-string-constants.remediation`
  - was: Move the icon out of a runtime-fetched web font, sprite sheet or full icon-library crate and into a static SVG string constant in the icons module, rendered inline through a single Icon component.
  - now: Move the icon out of a runtime-fetched web font, sprite sheet or a crate that looks icons up by name at runtime and into a static SVG string constant in the icons module, rendered inline through a single Icon component.
- `option.icons-come-from-a-rust-icon-library-crate-that-b.violates`
  - was: true
  - now: (taken out)
- `option.icons-come-from-a-rust-icon-library-crate-that-b.label`
  - was: Rust icon-library crate bundling full icon set
  - now: Rust icon-library crate with one type per icon
- `option.icons-come-from-a-rust-icon-library-crate-that-b.directive`
  - was: icons come from a Rust icon-library crate that bundles every icon from a popular icon set, and the application imports specific icons from that crate
  - now: icons come from a Rust icon-library crate that has one type for each icon of a popular icon set, and the application imports specific icons from that crate
- `option.icons-come-from-a-rust-icon-library-crate-that-b.why`
  - was: Grows the binary by the size of the full icon set regardless of how many icons the application actually uses, with no easy path to tree-shake unused icons out; the resulting binary is larger than necessary and the crate becomes a compile-time dependency that must be upgraded with the icon set.
  - now: With one type per icon only the icons in use reach the binary; the crate becomes a compile-time dependency that must be upgraded with the icon set.
