# Image, audio, embedding and moderation endpoints (#836)

One small file per SDK and language, and a no-entry twin for each. The tests in
`crates/checks/src/model_calls/tests/endpoint_kinds.rs` read each file with `include_str!`. Every
model id here is made up (`acme-*`); each call's model id names its kind, so a test can tell the
calls apart.
