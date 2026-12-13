# acme-no-ai-sample

A small made-up app with no AI library (#458). Everything in it is made up: the company, the names
and the data.

It exists for one acceptance case of the model call-site extractor: a repository with no AI
library has no AI inventory at all, not an empty section. Stack detection does not arm the
`ai-app` domain on it, and the extractor is never run.

To make that a real test rather than an empty one, the app holds look-alikes: a messaging client
with a `messages.create` call, a chat feature with its own `completions` helper, and comments and
strings that name model SDKs. None of them is a model call.
