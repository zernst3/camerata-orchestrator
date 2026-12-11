# Silent drops of the model call extractor (#872)

One small file per case. The tests in `crates/checks/src/model_calls/tests/silent_drops.rs` read
each file with `include_str!` and say what the extractor must give for it. Every model id here is
made up (`acme-*`).
