//! The operator's stop (#583): THE stop cancels every live batch at the provider, lists each one it
//! could not cancel with its id, and refuses every send after it.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use super::*;
use crate::ai_audit::{BatchApi, BatchSeam};
use crate::llm::{
    BatchItem, BatchRequestCounts, BatchResultRow, BatchStatus, CacheTtl, LlmPort, LlmRequest,
    LlmResponse,
};

fn reply() -> LlmResponse {
    LlmResponse {
        reported_model: None,
        cli_cost_usd: None,
        elapsed_ms: None,
        text: "{}".to_string(),
        model: "claude-sonnet-5-5".to_string(),
        backend: "api".to_string(),
        cost_usd: Some(0.01),
        input_tokens: Some(10),
        output_tokens: Some(1),
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
        or_cache_discount: None,
        truncated: false,
    }
}

/// A provider whose batches stay in progress until canceled.
#[derive(Default)]
struct Provider {
    submits: AtomicUsize,
    sends: AtomicUsize,
    cancels: Mutex<Vec<String>>,
    /// Batch ids whose cancel the provider refuses.
    refuse_cancel: Vec<String>,
    /// Batch ids whose cancel never answers.
    hang_cancel: Vec<String>,
    /// Batch ids that read "ended" when polled.
    ended: Vec<String>,
    /// Batch ids whose cancel panics (a broken provider implementation).
    panic_cancel: Vec<String>,
}

#[async_trait::async_trait]
impl LlmPort for Provider {
    async fn complete(&self, _req: LlmRequest) -> anyhow::Result<LlmResponse> {
        self.sends.fetch_add(1, Ordering::SeqCst);
        Ok(reply())
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        let r = self.complete(req).await?;
        on_delta(&r.text);
        Ok(r)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[async_trait::async_trait]
impl BatchApi for Provider {
    fn has_api_key(&self) -> bool {
        true
    }
    fn realtime(&self) -> &dyn LlmPort {
        self
    }
    async fn count_input_tokens(&self, _req: &LlmRequest, _model: &str) -> Option<u64> {
        None
    }
    async fn submit(&self, _items: Vec<BatchItem>) -> anyhow::Result<String> {
        let n = self.submits.fetch_add(1, Ordering::SeqCst);
        Ok(format!("msgbatch_acme_{n}"))
    }
    async fn poll(&self, batch_id: &str) -> anyhow::Result<BatchStatus> {
        Ok(BatchStatus {
            processing_status: if self.ended.iter().any(|e| e == batch_id) {
                "ended"
            } else {
                "in_progress"
            }
            .to_string(),
            request_counts: BatchRequestCounts::default(),
        })
    }
    async fn fetch(&self, _batch_id: &str, _ttl: CacheTtl) -> anyhow::Result<Vec<BatchResultRow>> {
        Ok(Vec::new())
    }
    async fn cancel_batch(&self, batch_id: &str) -> anyhow::Result<()> {
        self.cancels.lock().unwrap().push(batch_id.to_string());
        if self.hang_cancel.iter().any(|h| h == batch_id) {
            std::future::pending::<()>().await;
        }
        if self.panic_cancel.iter().any(|p| p == batch_id) {
            panic!("the stand-in cancel panicked");
        }
        if self.refuse_cancel.iter().any(|r| r == batch_id) {
            anyhow::bail!("Message Batches API HTTP 500: internal error");
        }
        Ok(())
    }
}

/// The run's seam over `provider`, and the batch API inside it.
fn seam(provider: Arc<Provider>, control: &Arc<RunControl>) -> Box<dyn LlmPort + 'static> {
    let base = Box::leak(Box::new(BatchSeam::new(provider)));
    crate::network_wait::wrap(base, control.clone())
}

fn api_of(seam: &dyn LlmPort) -> &dyn BatchApi {
    seam.as_any()
        .downcast_ref::<BatchSeam>()
        .expect("a batch seam stays a batch seam")
        .api()
}

#[tokio::test]
async fn the_stop_cancels_every_live_batch_at_the_provider() {
    let provider = Arc::new(Provider::default());
    let control = Arc::new(RunControl::new());
    let seam = seam(provider.clone(), &control);
    let api = api_of(seam.as_ref());
    let a = api.submit(Vec::new()).await.unwrap();
    let b = api.submit(Vec::new()).await.unwrap();
    assert_eq!(control.live_batches(), vec![a.clone(), b.clone()]);

    let report = control.stop().await;
    assert_eq!(report.canceled, vec![a.clone(), b.clone()]);
    assert!(report.not_canceled.is_empty());
    let mut asked = provider.cancels.lock().unwrap().clone();
    asked.sort();
    assert_eq!(asked, vec![a, b]);
    assert!(control.live_batches().is_empty());
    // A second stop cancels nothing twice.
    let again = control.stop().await;
    assert!(again.canceled.is_empty());
    assert_eq!(provider.cancels.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn a_batch_the_provider_will_not_cancel_is_listed_with_its_id() {
    let provider = Arc::new(Provider {
        refuse_cancel: vec!["msgbatch_acme_1".to_string()],
        ..Provider::default()
    });
    let control = Arc::new(RunControl::new());
    let seam = seam(provider.clone(), &control);
    let api = api_of(seam.as_ref());
    api.submit(Vec::new()).await.unwrap();
    api.submit(Vec::new()).await.unwrap();
    let report = control.stop().await;
    assert_eq!(report.canceled, vec!["msgbatch_acme_0".to_string()]);
    assert_eq!(report.not_canceled.len(), 1);
    assert_eq!(report.not_canceled[0].batch_id, "msgbatch_acme_1");
    assert!(
        report.not_canceled[0].error.contains("HTTP 500"),
        "{:?}",
        report.not_canceled[0]
    );
}

#[tokio::test(start_paused = true)]
async fn a_cancel_that_never_answers_is_listed_after_the_timeout() {
    let provider = Arc::new(Provider {
        hang_cancel: vec!["msgbatch_acme_0".to_string()],
        ..Provider::default()
    });
    let control = Arc::new(RunControl::new());
    let seam = seam(provider.clone(), &control);
    api_of(seam.as_ref()).submit(Vec::new()).await.unwrap();
    let started = tokio::time::Instant::now();
    let report = control.stop().await;
    assert_eq!(started.elapsed(), CANCEL_TIMEOUT);
    assert_eq!(report.not_canceled.len(), 1);
    assert_eq!(report.not_canceled[0].batch_id, "msgbatch_acme_0");
}

#[tokio::test]
async fn a_batch_that_ended_or_was_fetched_is_not_canceled() {
    let provider = Arc::new(Provider {
        ended: vec!["msgbatch_acme_0".to_string()],
        ..Provider::default()
    });
    let control = Arc::new(RunControl::new());
    let seam = seam(provider.clone(), &control);
    let api = api_of(seam.as_ref());
    let ended = api.submit(Vec::new()).await.unwrap();
    let fetched = api.submit(Vec::new()).await.unwrap();
    let live = api.submit(Vec::new()).await.unwrap();
    api.poll(&ended).await.unwrap();
    api.fetch(&fetched, CacheTtl::OneHour).await.unwrap();
    // A resume polling a batch an earlier process submitted learns it is live.
    api.poll("msgbatch_earlier").await.unwrap();
    assert_eq!(
        control.live_batches(),
        vec![
            "msgbatch_acme_2".to_string(),
            "msgbatch_earlier".to_string()
        ]
    );
    let report = control.stop().await;
    assert_eq!(report.canceled, vec![live, "msgbatch_earlier".to_string()]);
}

#[tokio::test]
async fn after_the_stop_no_send_and_no_batch_leaves_the_run() {
    let provider = Arc::new(Provider::default());
    let control = Arc::new(RunControl::new());
    let seam = seam(provider.clone(), &control);
    seam.complete(LlmRequest::new("before")).await.unwrap();
    control.stop().await;
    let e = seam
        .complete(LlmRequest::new("after"))
        .await
        .expect_err("a send after the stop is refused");
    assert_eq!(
        crate::failure::classify_error(&e),
        FailureClass::OutageStop,
        "{e:#}"
    );
    let e = api_of(seam.as_ref())
        .submit(Vec::new())
        .await
        .expect_err("a batch after the stop is refused");
    assert!(e.to_string().contains("operator stopped"), "{e:#}");
    assert_eq!(provider.sends.load(Ordering::SeqCst), 1);
    assert_eq!(provider.submits.load(Ordering::SeqCst), 0);
    assert!(control.network_wait().is_stopped());
}

#[tokio::test]
async fn a_stop_cancels_the_live_batches_before_the_run_is_dropped() {
    let provider = Arc::new(Provider::default());
    let control = Arc::new(RunControl::new());
    let seam = seam(provider.clone(), &control);
    let api = api_of(seam.as_ref());
    let (go, stop) = tokio::sync::oneshot::channel::<()>();
    let run = async {
        api.submit(Vec::new()).await.unwrap();
        let _ = go.send(());
        // The run waits on its batch for ever.
        std::future::pending::<()>().await;
    };
    let ended = run_until_stopped(&control, run, async {
        let _ = stop.await;
    })
    .await;
    match ended {
        Ended::Stopped(report) => assert_eq!(report.canceled, vec!["msgbatch_acme_0".to_string()]),
        Ended::Finished(()) => panic!("the run cannot finish"),
    }
}

#[tokio::test(start_paused = true)]
async fn a_stop_with_no_submit_on_its_way_does_not_wait_out_the_drain() {
    // #994: the command line's stop e2e test lost its 5 s bound, which was what caught a stop
    // that waits out the drain. On a paused clock time moves only when every task sleeps, so a
    // stop that waited for the drain would end exactly `STOP_DRAIN` after the signal; with no
    // submit on its way it must not wait at all. A count of virtual time, not a wall time.
    let provider = Arc::new(Provider::default());
    let control = Arc::new(RunControl::new());
    let seam = seam(provider.clone(), &control);
    let api = api_of(seam.as_ref());
    let (go, stop) = tokio::sync::oneshot::channel::<()>();
    let run = async {
        api.submit(Vec::new()).await.unwrap();
        let _ = go.send(());
        // The run waits on its batch for ever, so it never finishes on its own.
        std::future::pending::<()>().await;
    };
    let signalled = std::cell::Cell::new(None);
    let ended = run_until_stopped(&control, run, async {
        let _ = stop.await;
        assert_eq!(
            control.submits_in_flight(),
            0,
            "the submit already answered"
        );
        signalled.set(Some(tokio::time::Instant::now()));
    })
    .await;
    let waited = signalled.get().expect("the stop fired").elapsed();
    assert!(
        waited < STOP_DRAIN,
        "the stop waited {waited:?}, the whole drain of {STOP_DRAIN:?}"
    );
    match ended {
        Ended::Stopped(report) => {
            assert_eq!(report.canceled, vec!["msgbatch_acme_0".to_string()]);
            assert!(report.not_canceled.is_empty(), "{:?}", report.not_canceled);
        }
        Ended::Finished(()) => panic!("the run cannot finish"),
    }
}

/// A provider whose submit is held until the test lets it answer.
struct HeldSubmit {
    inner: Provider,
    release: tokio::sync::Notify,
    entered: tokio::sync::Notify,
}

#[async_trait::async_trait]
impl BatchApi for HeldSubmit {
    fn has_api_key(&self) -> bool {
        true
    }
    fn realtime(&self) -> &dyn LlmPort {
        &self.inner
    }
    async fn count_input_tokens(&self, _req: &LlmRequest, _model: &str) -> Option<u64> {
        None
    }
    async fn submit(&self, items: Vec<BatchItem>) -> anyhow::Result<String> {
        self.entered.notify_one();
        self.release.notified().await;
        self.inner.submit(items).await
    }
    async fn poll(&self, batch_id: &str) -> anyhow::Result<BatchStatus> {
        self.inner.poll(batch_id).await
    }
    async fn fetch(&self, batch_id: &str, ttl: CacheTtl) -> anyhow::Result<Vec<BatchResultRow>> {
        self.inner.fetch(batch_id, ttl).await
    }
    async fn cancel_batch(&self, batch_id: &str) -> anyhow::Result<()> {
        self.inner.cancel_batch(batch_id).await
    }
}

#[tokio::test]
async fn a_batch_accepted_as_the_run_stops_is_canceled_too() {
    let provider = Arc::new(HeldSubmit {
        inner: Provider::default(),
        release: tokio::sync::Notify::new(),
        entered: tokio::sync::Notify::new(),
    });
    let control = Arc::new(RunControl::new());
    let base = Box::leak(Box::new(BatchSeam::new(provider.clone())));
    let seam = crate::network_wait::wrap(base, control.clone());
    let api = api_of(seam.as_ref());
    let submit = api.submit(Vec::new());
    let stop_meanwhile = async {
        // The submit is on its way when the operator stops the run; the provider accepts it after.
        provider.entered.notified().await;
        let report = control.stop().await;
        provider.release.notify_one();
        report
    };
    let (id, report) = tokio::join!(submit, stop_meanwhile);
    let id = id.expect("the provider accepted the batch");
    assert!(
        report.canceled.is_empty(),
        "nothing was live when the stop began"
    );
    assert_eq!(
        *provider.inner.cancels.lock().unwrap(),
        vec![id],
        "the batch accepted after the stop began is canceled at once"
    );
    assert!(control.live_batches().is_empty());
}

#[tokio::test]
async fn a_meter_made_inside_the_run_links_its_outage_stop_to_the_run_control() {
    let control = Arc::new(RunControl::new());
    let meter = with_run_control(control.clone(), async {
        crate::ai_audit::UsageMeter::with_controls(crate::cost_cap::RunControls::default())
    })
    .await;
    assert!(!control.refuses_sends());
    // The outage stop trips: every wait ends, no send leaves, nothing is canceled.
    meter.health().note_failure(
        FailureClass::AuthOrBilling,
        "Anthropic API HTTP 401: invalid x-api-key",
    );
    assert!(meter.outage_stopped());
    assert!(
        control.refuses_sends(),
        "the stop reached the run's control"
    );
    assert!(control.network_wait().is_stopped());
    assert!(
        !control.is_stopped(),
        "an outage stop is not the operator's stop"
    );
    let e = control.refusal();
    assert_eq!(crate::failure::classify_error(&e), FailureClass::OutageStop);
    assert!(e.to_string().contains("could not be reached"), "{e:#}");

    // A meter made outside any run links to nothing.
    let alone = crate::ai_audit::UsageMeter::with_controls(crate::cost_cap::RunControls::default());
    alone
        .health()
        .note_failure(FailureClass::AuthOrBilling, "Anthropic API HTTP 401");
    assert!(alone.outage_stopped());
}

#[test]
fn a_hook_added_after_the_trip_runs_at_once() {
    let health = crate::run_health::RunHealth::default();
    health.note_failure(FailureClass::AuthOrBilling, "Anthropic API HTTP 401");
    let ran = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let r = ran.clone();
    health.on_trip(Box::new(move || r.store(true, Ordering::SeqCst)));
    assert!(ran.load(Ordering::SeqCst));
}

#[tokio::test]
async fn after_the_outage_stop_the_seam_sends_nothing_and_submits_no_batch() {
    // The stage's own admission refuses first; this is the seam's own refusal underneath it,
    // for a call that was already past admission.
    let provider = Arc::new(Provider::default());
    let control = Arc::new(RunControl::new());
    let seam = seam(provider.clone(), &control);
    control.note_outage_stop();
    let e = seam
        .complete(LlmRequest::new("after"))
        .await
        .expect_err("a send after the outage stop is refused");
    assert_eq!(
        crate::failure::classify_error(&e),
        FailureClass::OutageStop,
        "{e:#}"
    );
    assert!(e.to_string().contains("could not be reached"), "{e:#}");
    let mut sink = |_: &str| {};
    assert!(seam
        .complete_streaming(LlmRequest::new("after"), &mut sink)
        .await
        .is_err());
    assert!(api_of(seam.as_ref()).submit(Vec::new()).await.is_err());
    assert_eq!(provider.sends.load(Ordering::SeqCst), 0);
    assert_eq!(provider.submits.load(Ordering::SeqCst), 0);
    // Nothing is canceled: an outage stop is not the operator's stop.
    assert!(!control.is_stopped());
}

#[tokio::test]
async fn after_a_stop_polls_and_fetches_are_read_but_no_batch_is_submitted() {
    // Neither a poll nor a fetch is billed: a stopped run may still read what it paid for.
    for outage in [false, true] {
        let provider = Arc::new(Provider::default());
        let control = Arc::new(RunControl::new());
        let seam = seam(provider.clone(), &control);
        let api = api_of(seam.as_ref());
        let id = api.submit(Vec::new()).await.unwrap();
        if outage {
            control.note_outage_stop();
        } else {
            control.stop().await;
        }
        assert!(
            api.poll(&id).await.is_ok(),
            "outage={outage}: a poll after the stop"
        );
        assert!(
            api.fetch(&id, CacheTtl::OneHour).await.is_ok(),
            "outage={outage}: a fetch after the stop"
        );
        assert!(
            api.submit(Vec::new()).await.is_err(),
            "outage={outage}: a batch submitted after the stop"
        );
        assert_eq!(
            provider.submits.load(Ordering::SeqCst),
            1,
            "outage={outage}"
        );
    }
}

/// The command line's stop goes through [`run_until_stopped`]: the run keeps being polled while
/// the stop cancels, so a submit that was on its way when the signal came lands, and the batch the
/// provider accepted is canceled and named in the stop report. The run's
/// releaser stands for the provider answering the submit after the stop began.
async fn stopped_during_a_submit(provider: Arc<HeldSubmit>) -> StopReport {
    let control = Arc::new(RunControl::new());
    let base = Box::leak(Box::new(BatchSeam::new(provider.clone())));
    let seam = crate::network_wait::wrap(base, control.clone());
    let api = api_of(seam.as_ref());
    let run = async {
        let release_after_the_stop = async {
            while !control.is_stopped() {
                tokio::task::yield_now().await;
            }
            provider.release.notify_one();
        };
        let (submitted, ()) = tokio::join!(api.submit(Vec::new()), release_after_the_stop);
        submitted
    };
    let signal = async {
        provider.entered.notified().await;
    };
    match run_until_stopped(&control, run, signal).await {
        Ended::Stopped(report) => report,
        Ended::Finished(out) => panic!("the run finished before the stop: {out:?}"),
    }
}

#[tokio::test]
async fn a_batch_accepted_while_the_command_line_stop_runs_is_canceled_and_reported() {
    let provider = Arc::new(HeldSubmit {
        inner: Provider::default(),
        release: tokio::sync::Notify::new(),
        entered: tokio::sync::Notify::new(),
    });
    let report = stopped_during_a_submit(provider.clone()).await;
    assert_eq!(
        *provider.inner.cancels.lock().unwrap(),
        vec!["msgbatch_acme_0".to_string()],
        "the batch accepted during the stop was canceled at the provider"
    );
    assert_eq!(report.canceled, vec!["msgbatch_acme_0".to_string()]);
    assert!(report.not_canceled.is_empty(), "{report:?}");
}

#[tokio::test]
async fn a_batch_accepted_while_the_command_line_stop_runs_and_not_canceled_is_listed_by_id() {
    let provider = Arc::new(HeldSubmit {
        inner: Provider {
            refuse_cancel: vec!["msgbatch_acme_0".to_string()],
            ..Provider::default()
        },
        release: tokio::sync::Notify::new(),
        entered: tokio::sync::Notify::new(),
    });
    let report = stopped_during_a_submit(provider).await;
    assert_eq!(report.not_canceled.len(), 1, "{report:?}");
    assert_eq!(report.not_canceled[0].batch_id, "msgbatch_acme_0");
    assert!(
        report.not_canceled[0].error.contains("HTTP 500"),
        "{:?}",
        report.not_canceled[0]
    );
}

/// A stop the health record trips for a rate limit that would not clear refuses later parts in
/// those words, never as the provider "could not be reached".
#[tokio::test]
async fn a_rate_limit_stop_refuses_later_parts_naming_the_rate_limit() {
    let control = Arc::new(RunControl::new());
    let meter = with_run_control(control.clone(), async {
        crate::ai_audit::UsageMeter::with_controls(crate::cost_cap::RunControls::default())
    })
    .await;
    assert!(meter
        .health()
        .note_wait_exhausted("Anthropic API HTTP 429: rate_limit_error", 0));
    assert!(control.refuses_sends());
    let refusal = format!("{:#}", control.refusal());
    assert!(
        !refusal.contains("could not be reached"),
        "a rate limit stop says the provider could not be reached: {refusal}"
    );
    assert!(refusal.contains("rate limit"), "{refusal}");
}

/// #851: a cancel that panics (a broken provider implementation) does not take the stop down with
/// it: the batch it was canceling is listed by id as not canceled, the other batches are canceled
/// as usual, and the run folder's note names it. Before #851 the panic unwound through the stop and
/// no report was written at all.
#[tokio::test]
async fn a_cancel_that_panics_is_listed_by_id_and_the_others_are_still_canceled() {
    let provider = Arc::new(Provider {
        panic_cancel: vec!["msgbatch_acme_0".to_string()],
        ..Provider::default()
    });
    let control = Arc::new(RunControl::new());
    let seam = seam(provider.clone(), &control);
    let api = api_of(seam.as_ref());
    let broken = api.submit(Vec::new()).await.unwrap();
    let fine = api.submit(Vec::new()).await.unwrap();
    assert_eq!(broken, "msgbatch_acme_0");

    let report = control.stop().await;
    assert!(
        !report.at.is_empty(),
        "the stop's report says when: {report:?}"
    );
    assert_eq!(report.canceled, vec![fine.clone()]);
    assert_eq!(report.not_canceled.len(), 1, "{report:?}");
    assert_eq!(report.not_canceled[0].batch_id, broken);
    assert!(
        report.not_canceled[0]
            .error
            .contains("cancel it in the provider console"),
        "{report:?}"
    );
    assert!(
        !report.not_canceled[0].error.contains("stand-in"),
        "the panic's own text is not copied into the report: {report:?}"
    );

    // The forced exit's report (the command line's last resort) lists it the same way.
    let forced = control
        .cancel_reachable(Duration::from_secs(1), std::future::pending::<()>())
        .await;
    assert_eq!(forced.canceled, vec![fine]);
    assert_eq!(
        forced
            .not_canceled
            .iter()
            .map(|b| b.batch_id.as_str())
            .collect::<Vec<_>>(),
        vec![broken.as_str()],
        "{forced:?}"
    );
}

/// #851: a panicking cancel asked again by the forced exit is listed once, still by id.
#[tokio::test]
async fn a_forced_exit_whose_cancel_panics_lists_the_batch_it_was_canceling() {
    let provider = Arc::new(Provider {
        panic_cancel: vec!["msgbatch_acme_0".to_string()],
        ..Provider::default()
    });
    let control = Arc::new(RunControl::new());
    let seam = seam(provider.clone(), &control);
    let api = api_of(seam.as_ref());
    let broken = api.submit(Vec::new()).await.unwrap();

    let report = control
        .cancel_reachable(Duration::from_secs(1), std::future::pending::<()>())
        .await;
    assert!(report.canceled.is_empty(), "{report:?}");
    assert_eq!(report.not_canceled.len(), 1, "{report:?}");
    assert_eq!(report.not_canceled[0].batch_id, broken);
    assert_eq!(provider.cancels.lock().unwrap().clone(), vec![broken]);
}

/// #851 (found by cargo-mutants on `cancel_each`): one batch's cancel answering takes only that
/// batch off the canceling list. A batch whose cancel is still hanging stays on it, so a forced
/// exit that comes while the stop waits asks the provider again for that batch and lists it by id.
#[tokio::test]
async fn a_cancel_that_answers_leaves_a_hanging_cancel_for_the_forced_exit_to_ask_again() {
    let provider = Arc::new(Provider {
        hang_cancel: vec!["msgbatch_acme_0".to_string()],
        ..Provider::default()
    });
    let control = Arc::new(RunControl::new());
    let seam = seam(provider.clone(), &control);
    let api = api_of(seam.as_ref());
    let hanging = api.submit(Vec::new()).await.unwrap();
    let fine = api.submit(Vec::new()).await.unwrap();
    assert_eq!(hanging, "msgbatch_acme_0");

    // The stop waits on the hanging cancel (up to CANCEL_TIMEOUT); the other one answers at once.
    let stopping = tokio::spawn({
        let control = control.clone();
        async move { control.stop().await }
    });
    for _ in 0..200 {
        if provider.cancels.lock().unwrap().len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(
        provider.cancels.lock().unwrap().len(),
        2,
        "both cancels were asked"
    );

    let forced = control
        .cancel_reachable(Duration::from_millis(100), std::future::pending::<()>())
        .await;
    stopping.abort();
    assert!(
        !forced.at.is_empty(),
        "the forced exit's report says when: {forced:?}"
    );
    assert_eq!(forced.canceled, vec![fine], "{forced:?}");
    assert_eq!(
        forced
            .not_canceled
            .iter()
            .map(|b| b.batch_id.as_str())
            .collect::<Vec<_>>(),
        vec![hanging.as_str()],
        "{forced:?}"
    );
    let asked_again = provider
        .cancels
        .lock()
        .unwrap()
        .iter()
        .filter(|id| **id == hanging)
        .count();
    assert_eq!(
        asked_again, 2,
        "the forced exit asked again for the hanging batch"
    );
}
