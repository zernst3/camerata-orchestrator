use super::*;

// ─── spend meter ──────────────────────────────────────────────────────────────

/// What one provider turn cost: the usage the reply reported and the dollars it was priced at
/// from the model registry (`None` when the price or the usage is unknown).
#[derive(Debug, Clone, PartialEq)]
pub struct TurnCost {
    /// Who spent it: `agent`, `lead` or `delegate-child`.
    pub agent: String,
    pub model: String,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cache_read_input_tokens: u64,
    pub cache_creation_input_tokens: u64,
    pub cost_usd: Option<f64>,
}

#[derive(Debug, Default)]
struct SpendState {
    spent_usd: f64,
    turns: Vec<TurnCost>,
    /// A turn came back with a cost that could not be worked out: a limit can no longer be
    /// enforced, so a limited run admits nothing more.
    cost_unknown: bool,
    /// The ceilings of the requests admitted and not yet recorded: what could still be spent by
    /// requests in flight. Counted against the limit so concurrent drivers cannot each pass it.
    reserved_usd: f64,
    /// How many admitted requests are still in flight.
    in_flight: usize,
}

#[derive(Debug)]
struct SpendInner {
    /// `None` = no limit (the meter still counts).
    limit_usd: Option<f64>,
    /// Set when a limit was asked for that is not a positive dollar figure: every request is
    /// refused with this text rather than running unlimited.
    invalid: Option<String>,
    state: std::sync::Mutex<SpendState>,
}

/// The dollars a run has spent on model calls, shared by handle: a child agent given the run's
/// meter spends against the same limit. The loop asks [`Self::admit`] before every request and
/// reports every turn with [`Self::record`].
#[derive(Debug, Clone)]
pub struct SpendMeter(Arc<SpendInner>);

impl SpendMeter {
    pub(super) fn from_inner(limit_usd: Option<f64>, invalid: Option<String>) -> Self {
        Self(Arc::new(SpendInner {
            limit_usd,
            invalid,
            state: std::sync::Mutex::new(SpendState::default()),
        }))
    }

    /// A meter that counts and never stops a run.
    pub fn unlimited() -> Self {
        Self::from_inner(None, None)
    }

    /// A meter with a limit. `Err` unless `usd` is a positive, finite dollar amount (a limit of
    /// zero would read as "spend nothing" and still let the first request through).
    pub fn with_limit(usd: f64) -> Result<Self, String> {
        if usd.is_finite() && usd > 0.0 {
            Ok(Self::from_inner(Some(usd), None))
        } else {
            Err(format!(
                "the spend limit must be a positive dollar amount (got {usd})"
            ))
        }
    }

    pub fn limit_usd(&self) -> Option<f64> {
        self.0.limit_usd
    }

    /// True when both handles are the same meter (the run's, shared).
    pub fn same_meter(&self, other: &SpendMeter) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    fn state(&self) -> std::sync::MutexGuard<'_, SpendState> {
        self.0
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Dollars spent so far, by every driver sharing this meter.
    pub fn spent_usd(&self) -> f64 {
        self.state().spent_usd
    }

    /// Every turn recorded so far, in order.
    pub fn turns(&self) -> Vec<TurnCost> {
        self.state().turns.clone()
    }

    /// Record one turn. A turn with no cost marks the meter unable to enforce its limit.
    pub fn record(&self, turn: TurnCost) {
        let mut st = self.state();
        match turn.cost_usd {
            Some(c) => st.spent_usd += c,
            None => st.cost_unknown = true,
        }
        st.turns.push(turn);
    }

    /// May the next request be sent? `Ok` with no limit. With a limit the answer is no when the
    /// model has no list price, when an earlier turn could not be costed, when the limit is
    /// already spent, or when what is spent, plus what the requests still in flight could cost,
    /// plus `ceiling_usd` (the most this one request could cost) would pass it. The very first
    /// request of a run (nothing spent, nothing in flight) is always admitted once the model is
    /// priced, as the inspection's meter does, so a limit smaller than one request still lets
    /// that one finish. The text is the reason, ready for the run's result.
    ///
    /// Admission is atomic: the check and the reservation of this request's ceiling happen under
    /// one lock, so drivers sharing the meter cannot each pass the limit by one request. The
    /// reservation is released when the returned guard is dropped; the caller records the turn
    /// first and then drops it.
    pub fn admit(
        &self,
        model: &str,
        ceiling_usd: impl FnOnce() -> Option<f64>,
    ) -> Result<SpendReservation, String> {
        if let Some(why) = &self.0.invalid {
            return Err(why.clone());
        }
        let Some(limit) = self.0.limit_usd else {
            return Ok(SpendReservation {
                inner: None,
                usd: 0.0,
            });
        };
        if !crate::llm::is_priced(model) {
            return Err(format!(
                "the spend limit of ${limit:.2} cannot be enforced: `{model}` has no price in the \
                 model registry, so what its requests cost cannot be counted"
            ));
        }
        let mut st = self.state();
        if st.cost_unknown {
            return Err(format!(
                "the spend limit of ${limit:.2} cannot be enforced: the cost of a turn could not be \
                 counted, so the run stopped"
            ));
        }
        let turns = st.turns.len();
        if st.spent_usd >= limit {
            return Err(format!(
                "the spend limit of ${limit:.2} was reached (${:.2} spent over {turns} turns)",
                st.spent_usd
            ));
        }
        let ceiling = ceiling_usd();
        let reserve = if st.spent_usd > 0.0 || st.in_flight > 0 {
            match ceiling {
                Some(c) if st.spent_usd + st.reserved_usd + c > limit => {
                    return Err(format!(
                        "the next request could cost up to ${c:.2}, which would pass the spend \
                         limit of ${limit:.2} (${:.2} spent over {turns} turns, ${:.2} reserved \
                         for {} requests in flight)",
                        st.spent_usd, st.reserved_usd, st.in_flight
                    ));
                }
                Some(c) => c,
                None => {
                    return Err(format!(
                        "the spend limit of ${limit:.2} cannot be enforced: the next request \
                         cannot be priced"
                    ));
                }
            }
        } else {
            // The first request of the run: admitted, and its ceiling held back so a request
            // that starts while it is in flight is checked against it.
            ceiling.unwrap_or(0.0)
        };
        st.reserved_usd += reserve;
        st.in_flight += 1;
        drop(st);
        Ok(SpendReservation {
            inner: Some(self.0.clone()),
            usd: reserve,
        })
    }
}

/// The ceiling of one admitted request, held against the spend limit until the request's turn is
/// recorded. Dropping it releases the hold, so a request that fails or is refused part-way never
/// leaves the limit reserved.
#[derive(Debug)]
#[must_use = "dropping the reservation releases it; hold it until the turn is recorded"]
pub struct SpendReservation {
    /// `None` for an unlimited meter, which reserves nothing.
    inner: Option<Arc<SpendInner>>,
    usd: f64,
}

impl Drop for SpendReservation {
    fn drop(&mut self) {
        let Some(inner) = &self.inner else {
            return;
        };
        let mut st = inner
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        st.reserved_usd = (st.reserved_usd - self.usd).max(0.0);
        st.in_flight = st.in_flight.saturating_sub(1);
    }
}

impl Default for SpendMeter {
    fn default() -> Self {
        Self::unlimited()
    }
}

/// What one turn cost, in dollars: the provider's own figure when the reply carried one, else
/// the model registry's list price for the tokens it reported. `None` when the tokens or the
/// price are unknown.
///
/// The Anthropic reply's `input_tokens` counts only the uncached input, so the cache read and
/// cache write tokens are added back before pricing (the arithmetic wants the whole prompt).
pub(super) fn price_turn(driver: &ApiAgentDriver, resp: &LlmResponse) -> Option<f64> {
    if let Some(c) = resp.cost_usd {
        return Some(c);
    }
    let input = resp.input_tokens?.checked_add(
        resp.cache_read_input_tokens
            .saturating_add(resp.cache_creation_input_tokens),
    )?;
    let usage = crate::llm::CallUsage {
        input: Some(input),
        output: Some(resp.output_tokens?),
        cache_read: resp.cache_read_input_tokens,
        cache_creation: resp.cache_creation_input_tokens,
        cache_creation_1h: None,
    };
    let basis = crate::llm::PriceBasis::realtime();
    if let Some(c) = crate::llm::usage_cost_usd(&driver.model, &usage, basis)
        .or_else(|| crate::llm::usage_cost_usd(&resp.model, &usage, basis))
    {
        return Some(c);
    }
    // An OpenRouter model: its list price is in the registry the completer was built with.
    let or = driver
        .completer
        .as_any()
        .downcast_ref::<crate::llm::OpenRouterCompleter>()?;
    let entry = or
        .registry_for_agent()
        .all_entries()
        .into_iter()
        .find(|e| e.id == driver.model && e.price_known)?;
    Some(
        usage.input? as f64 * entry.price_in / 1_000_000.0
            + usage.output? as f64 * entry.price_out / 1_000_000.0,
    )
}

pub(super) fn turn_cost(
    driver: &ApiAgentDriver,
    resp: &LlmResponse,
    cost_usd: Option<f64>,
) -> TurnCost {
    TurnCost {
        agent: driver.agent_label.clone(),
        model: driver.model.clone(),
        input_tokens: resp.input_tokens,
        output_tokens: resp.output_tokens,
        cache_read_input_tokens: resp.cache_read_input_tokens,
        cache_creation_input_tokens: resp.cache_creation_input_tokens,
        cost_usd,
    }
}

/// The most one request could cost: the whole conversation at the full input rate (about three
/// bytes a token, on the high side) plus the output cap at the output rate. `None` when the
/// model has no list price. The loop adds this to what is already spent before it sends.
pub(super) fn request_ceiling_usd(
    model: &str,
    system: Option<&str>,
    messages: &[Value],
    tool_schemas: &[Value],
) -> Option<f64> {
    let bytes = system.map_or(0, str::len)
        + messages.iter().map(|m| m.to_string().len()).sum::<usize>()
        + tool_schemas
            .iter()
            .map(|t| t.to_string().len())
            .sum::<usize>();
    ceiling_usd_for(model, bytes, AGENT_MAX_OUTPUT_TOKENS)
}

/// [`request_ceiling_usd`] for a Messages body already built: its whole text is the input and its
/// own `max_tokens` the output cap. The finder's API agent counts a timed-out call at this.
pub(crate) fn request_ceiling_usd_for_body(model: &str, body: &Value) -> Option<f64> {
    let output = body["max_tokens"]
        .as_u64()
        .unwrap_or(AGENT_MAX_OUTPUT_TOKENS);
    ceiling_usd_for(model, body.to_string().len(), output)
}

fn ceiling_usd_for(model: &str, input_bytes: usize, output_tokens: u64) -> Option<f64> {
    let usage = crate::llm::CallUsage {
        input: Some(input_bytes as u64 / 3 + 1),
        output: Some(output_tokens),
        cache_read: 0,
        cache_creation: 0,
        cache_creation_1h: None,
    };
    crate::llm::usage_cost_usd(model, &usage, crate::llm::PriceBasis::realtime())
}
