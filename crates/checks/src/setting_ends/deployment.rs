//! What a compose file, `fly.toml` and a `Dockerfile` say about the programs they start. Only the
//! names of settings are taken, and only when a value stands there: `A: ${A}` hands on what
//! somebody else has to set. What follows for a package is in [`super::programs`].

/// A name and the line it stands on, from zero.
pub(super) type Named<'t> = (&'t str, usize);

/// Whether `value` is one, and not only what comes from outside. `${A:-x}` has its own.
fn is_value(value: &str) -> bool {
    let value = value.split(" #").next().unwrap_or_default().trim();
    let value = value.trim_matches(['"', '\'']);
    let has_own = value
        .split_once(":-")
        .is_some_and(|(_, own)| !own.starts_with('}') && !own.starts_with('$'));
    !value.is_empty() && !value.starts_with('#') && (!value.contains('$') || has_own)
}

#[derive(Default)]
pub(super) struct Service<'t> {
    pub(super) name: &'t str,
    /// The image it starts, or gives its own build as a name.
    pub(super) image: Option<&'t str>,
    pub(super) context: Option<&'t str>,
    pub(super) dockerfile: Option<&'t str>,
    pub(super) target: Option<&'t str>,
    /// Folders of the repository that it sees while it runs.
    pub(super) mounts: Vec<&'t str>,
    pub(super) names: Vec<Named<'t>>,
    /// All names it is given, also those whose value comes from outside.
    pub(super) given: Vec<Named<'t>>,
    /// What only builds the image.
    pub(super) args: Vec<Named<'t>>,
    /// No service: a part under `x-..` that services take over.
    pub(super) is_shared: bool,
    /// It takes over a part of the file: `environment: *env`.
    pub(super) takes_shared: bool,
    /// It gives a part of itself to others: `environment: &env`.
    pub(super) lends: bool,
    /// It gets a whole file of settings.
    pub(super) takes_file: bool,
}

/// The services of a compose file, and whether what each one builds could be read. Read by lines:
/// what stands in braces or is taken from another place is not.
pub(super) fn compose(text: &str) -> (Vec<Service<'_>>, bool) {
    let mut services: Vec<Service<'_>> = Vec::new();
    let mut shared: Vec<Service<'_>> = Vec::new();
    let mut all_read = true;
    // The keys around the line, each with its depth.
    let mut around: Vec<(usize, &str)> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let inner = line.trim();
        if inner.is_empty() || inner.starts_with('#') {
            continue;
        }
        let depth = line.len() - line.trim_start().len();
        let entry = inner.strip_prefix("- ").map(str::trim);
        // A list may stand as deep as its key.
        around.retain(|(d, _)| *d < depth || (entry.is_some() && *d == depth));
        let keys: Vec<&str> = around.iter().map(|(_, key)| *key).collect();
        if let (["services", _, ..], Some(service)) = (keys.as_slice(), services.last_mut()) {
            let value = inner.trim_start_matches("- ");
            let value = value
                .split_once(": ")
                .map_or(value, |(_, value)| value.trim());
            service.takes_shared |= value.starts_with('*') || value.starts_with("[*");
            service.lends |= value.starts_with('&');
        }
        if let Some(entry) = entry {
            let entry = entry.split(" #").next().unwrap_or(entry).trim();
            let entry = entry.trim_matches(['"', '\'']);
            match (keys.as_slice(), services.last_mut()) {
                (["services", _, "environment"], Some(service)) => {
                    let name = entry.split('=').next().unwrap_or(entry);
                    service.given.push((name, i));
                    let pair = entry.split_once('=');
                    if let Some((name, _)) = pair.filter(|(_, value)| is_value(value)) {
                        service.names.push((name, i));
                    }
                }
                (["services", _, "build", "args"], Some(service)) => {
                    let name = entry.split('=').next().unwrap_or(entry);
                    service.args.push((name, i));
                }
                (["services", _, "volumes"], Some(service)) if entry.starts_with('.') => {
                    service.mounts.extend(entry.split(':').next());
                }
                ([part, ..], _) if part.starts_with("x-") => {
                    let pair = entry.split_once('=');
                    if let (Some(part), Some((name, _))) = (shared.last_mut(), pair) {
                        part.given.push((name, i));
                    }
                }
                _ => {}
            }
            continue;
        }
        let Some((key, value)) = inner.split_once(':') else {
            continue;
        };
        let value = value.split(" #").next().unwrap_or_default().trim();
        let key = key.trim_matches(['"', '\'']);
        let written = value.trim_matches(['"', '\'']);
        let is_elsewhere = written.contains(['$', '{', '*']);
        match (keys.as_slice(), services.last_mut()) {
            (["services"], _) => {
                all_read &= value.is_empty() || value.starts_with('&');
                services.push(Service {
                    name: key,
                    ..Service::default()
                });
            }
            (["services", _], _) if matches!(key, "<<" | "extends") => all_read = false,
            (["services", _], _) if key == "build" && is_elsewhere => all_read = false,
            (["services", _, "build"], _) if is_elsewhere || key == "<<" => all_read = false,
            (["services", _], Some(service)) if key == "build" && !value.is_empty() => {
                service.context = Some(written);
            }
            (["services", _], Some(service)) if key == "env_file" => service.takes_file = true,
            (["services", _], Some(service)) if key == "image" => service.image = Some(written),
            (["services", _, "build", "args"], Some(service)) => service.args.push((key, i)),
            (["services", _, "build"], Some(service)) => match key {
                "context" => service.context = Some(written),
                "dockerfile" => service.dockerfile = Some(written),
                "target" => service.target = Some(written),
                _ => {}
            },
            (["services", _, "environment"], Some(service)) => {
                service.given.push((key, i));
                if is_value(value) {
                    service.names.push((key, i));
                }
            }
            ([], _) if key.starts_with("x-") => shared.push(Service {
                is_shared: true,
                ..Service::default()
            }),
            ([part, ..], _) if part.starts_with("x-") => {
                if let Some(part) = shared.last_mut() {
                    part.given.push((key, i));
                }
            }
            _ => {}
        }
        around.push((depth, key));
    }
    super::taken_over::fill(text, &mut services);
    services.extend(shared);
    (services, all_read)
}

#[derive(Default)]
pub(super) struct Fly<'t> {
    /// The names under `[env]`.
    pub(super) names: Vec<Named<'t>>,
    pub(super) dockerfile: Option<&'t str>,
    /// It takes a finished image, one stage or another tool.
    pub(super) builds_otherwise: bool,
}

pub(super) fn fly(text: &str) -> Fly<'_> {
    let mut found = Fly::default();
    let mut section = "";
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.starts_with('[') {
            section = line.split('#').next().unwrap_or(line).trim();
        } else if let Some((name, value)) = line.split_once('=') {
            let name = name.trim().trim_matches(['"', '\'']);
            match (section, name) {
                ("[env]", _) if is_value(value) => found.names.push((name, i)),
                ("[build]", "dockerfile") => {
                    let value = value.split(" #").next().unwrap_or_default().trim();
                    found.dockerfile = Some(value.trim_matches(['"', '\'']));
                }
                ("[build]", _) => found.builds_otherwise = true,
                _ => {}
            }
        }
    }
    found
}

/// One stage of a `Dockerfile`.
struct Stage<'t> {
    name: &'t str,
    from: &'t str,
    /// What it copies from the folder that it is built from.
    copies: Vec<&'t str>,
    /// What `ENV` names, and whether it has a value there.
    names: Vec<(Named<'t>, bool)>,
}

/// The sources of a `COPY`. What comes from another stage or from the web is none.
fn copied<'t>(words: impl Iterator<Item = &'t str>) -> Vec<&'t str> {
    let words = words.flat_map(|word| word.split([',', '[', ']']));
    let words: Vec<&str> = words
        .map(|word| word.trim_matches(['"', '\'']))
        .filter(|word| !word.is_empty())
        .collect();
    if words.iter().any(|w| w.starts_with("--from")) {
        return Vec::new();
    }
    let mut words: Vec<&str> = words.into_iter().filter(|w| !w.starts_with("--")).collect();
    // The last one is the place in the image.
    words.pop();
    words.retain(|w| !w.contains("://") && !w.starts_with("<<"));
    words
}

fn stages(text: &str) -> Vec<Stage<'_>> {
    let mut stages: Vec<Stage<'_>> = Vec::new();
    let mut goes_on = false;
    // The words of a `COPY` that goes on in the next line.
    let mut copy: Option<Vec<&str>> = None;
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if let Some(words) = &mut copy {
            if !line.starts_with('#') {
                words.extend(line.trim_end_matches('\\').split_whitespace());
                if !line.ends_with('\\') {
                    let words = copy.take().unwrap_or_default();
                    let all = copied(words.into_iter());
                    stages
                        .last_mut()
                        .iter_mut()
                        .for_each(|s| s.copies.extend(&all));
                }
            }
            continue;
        }
        let (first, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let is_env = goes_on || first.eq_ignore_ascii_case("ENV");
        let is_copy = first.eq_ignore_ascii_case("COPY") || first.eq_ignore_ascii_case("ADD");
        if let (true, false, Some(stage)) = (is_copy, goes_on, stages.last_mut()) {
            match line.ends_with('\\') {
                true => copy = Some(rest.trim_end_matches('\\').split_whitespace().collect()),
                false => stage.copies.extend(copied(rest.split_whitespace())),
            }
        }
        if !goes_on && first.eq_ignore_ascii_case("FROM") {
            let words: Vec<&str> = rest
                .split_whitespace()
                .filter(|w| !w.starts_with("--"))
                .collect();
            stages.push(Stage {
                name: words.get(2).copied().unwrap_or_default(),
                from: words.first().copied().unwrap_or_default(),
                names: Vec::new(),
                copies: Vec::new(),
            });
        } else if let (true, Some(stage)) = (is_env, stages.last_mut()) {
            let pairs = if goes_on { line } else { rest.trim() };
            let pairs = pairs.trim_end_matches('\\').trim();
            match pairs.split_once(char::is_whitespace) {
                // The older form: `ENV NAME value`.
                Some((name, value)) if !name.contains('=') => {
                    stage.names.push(((name, i), is_value(value)));
                }
                _ => stage.names.extend(
                    pairs
                        .split_whitespace()
                        .filter_map(|pair| pair.split_once('='))
                        .map(|(name, value)| ((name, i), is_value(value))),
                ),
            }
        }
        goes_on = is_env && line.ends_with('\\');
    }
    stages
}

/// What `ENV` gives in a `Dockerfile`.
pub(super) struct Docker<'t> {
    /// The names with a value in the last stage, and in the stages it starts from.
    pub(super) given: Vec<Named<'t>>,
    /// All names of these stages.
    pub(super) named: Vec<Named<'t>>,
    /// The names of the other stages, which may be for a build or for another image.
    pub(super) of_others: Vec<Named<'t>>,
    /// The image under the last stage.
    pub(super) image: &'t str,
    /// What any stage copies from the folder that the image is built from.
    pub(super) copies: Vec<&'t str>,
    /// The images that a file is copied out of.
    pub(super) from_images: Vec<&'t str>,
    /// It starts a program that it got from the web: `CMD ["/agent", "python", "a.py"]`.
    pub(super) starts_from_web: bool,
}

/// Whether the program that an image starts was loaded from the web while it was built.
fn starts_from_web(text: &str) -> bool {
    let is_loaded = |path: &str| {
        let after = ["-o ", "-O ", "--output "]
            .iter()
            .flat_map(|sign| text.split(sign).skip(1));
        let mut loaded = after.filter_map(|rest| rest.split_whitespace().next());
        loaded.any(|to| to.trim_matches(['"', '\'', ';', '\\']) == path)
    };
    let starts = text.lines().filter_map(|line| {
        let line = line.trim();
        line.strip_prefix("CMD").or(line.strip_prefix("ENTRYPOINT"))
    });
    let mut first = starts.filter_map(|rest| {
        let mut words = rest.split([' ', '[', ',', '"', '\'', ']']);
        words.find(|word| !word.is_empty())
    });
    first.any(|program| program.starts_with('/') && is_loaded(program))
}

/// The images behind `COPY --from=acme/agent`. A plain word is a stage, or an official image.
fn from_images(text: &str) -> Vec<&str> {
    let words = text
        .lines()
        .filter(|line| line.trim_start().starts_with("COPY"));
    let words = words.flat_map(str::split_whitespace);
    let images = words.filter_map(|word| word.strip_prefix("--from="));
    images.filter(|image| image.contains('/')).collect()
}

pub(super) fn docker(text: &str) -> Docker<'_> {
    let stages = stages(text);
    let mut image = "";
    let mut wanted = stages.len().checked_sub(1);
    let mut last = Vec::new();
    while let Some(at) = wanted {
        last.push(at);
        image = stages[at].from;
        wanted = stages[..at]
            .iter()
            .rposition(|s| !s.name.is_empty() && s.name.eq_ignore_ascii_case(image));
    }
    let all = |at: &usize| stages[*at].names.iter().copied();
    let named: Vec<(Named<'_>, bool)> = last.iter().flat_map(all).collect();
    let others = (0..stages.len()).filter(|at| !last.contains(at));
    let others: Vec<usize> = others.collect();
    Docker {
        given: named.iter().filter(|n| n.1).map(|n| n.0).collect(),
        named: named.iter().map(|n| n.0).collect(),
        of_others: others.iter().flat_map(all).map(|n| n.0).collect(),
        image,
        from_images: from_images(text),
        starts_from_web: starts_from_web(text),
        copies: stages
            .iter()
            .flat_map(|s| s.copies.iter().copied())
            .collect(),
    }
}
