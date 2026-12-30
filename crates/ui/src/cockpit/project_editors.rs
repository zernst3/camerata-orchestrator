//! Per-project editors: product brief, operating principles, hierarchy schema, memory.

use super::kept_forms::{read_again, save_form, use_field, NotSavedLine};
use super::*;

/// The `data-control` marks of the product brief.
pub(super) const BRIEF: &str = "product-brief";
pub(super) const SAVE_BRIEF: &str = "product-brief-save";
/// The marks of a learning in the list and of the form that changes it.
pub(super) const LEARNING: &str = "learning";
pub(super) const EDITED_LEARNING: &str = "learning-edited";
pub(super) const SAVE_LEARNING: &str = "learning-save";
pub(super) const CANCEL_LEARNING: &str = "learning-cancel";
/// The form of a learning stays open after **Save** when it holds something newer.
pub(super) const TYPED_SINCE: &str =
    "The entry is saved. What stands in the form now is not saved yet.";

/// Editor for the per-project PRODUCT BRIEF (#112): a scaffolded free-text area + Save. The brief
/// feeds agent grounding (the "why / for-whom / quality bar") and travels with the project export.
#[component]
pub(super) fn ProductBriefEditor(project: ProjectView, refresh: Signal<u32>) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let field = use_field(&project.id, "product-brief", || {
        project.product_brief.clone()
    });
    let mut brief = field.text;
    let mut saving = use_signal(|| false);
    let pid = project.id;
    rsx! {
        div { class: "soft-ctx-card",
            p { class: "soft-ctx-title", "Product brief" }
            p { class: "soft-ctx-sub",
                "What this product is, who it's for, the quality bar, the non-negotiables. Agents read \
                 it ABOVE the rules to make judgment calls the per-story spec didn't anticipate. \
                 Travels with the project export."
            }
            textarea {
                class: "soft-ctx-brief",
                "data-control": BRIEF,
                rows: 9,
                placeholder: "## What is this product?\n(one paragraph: what it does, for whom)\n\n## Who uses it, and what do they care about most?\n\n## What does \"good\" look like here? (the quality bar)\n\n## Non-negotiables\n\n## Out of scope / non-goals",
                value: "{brief}",
                disabled: saving(),
                oninput: move |e| brief.set(e.value()),
            }
            button {
                class: "btn-run",
                "data-control": SAVE_BRIEF,
                disabled: saving(),
                onclick: move |_| {
                    let pid = pid.clone();
                    let b = brief();
                    saving.set(true);
                    let (folder, to, sent) = (app_folder(), pid.clone(), b.clone());
                    save_form(
                        &pid,
                        async move { set_product_brief(&folder, &to, &sent).await },
                        move |ok| if *ok {
                            field.stored(b.clone());
                            read_again(refresh);
                            crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, "Product brief saved.");
                        } else {
                            crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, "Could not save the brief.");
                        },
                        move |_| saving.set(false),
                    );
                },
                if saving() { "Saving\u{2026}" } else { "Save brief" }
            }
            NotSavedLine { when: field.is_unsaved() }
        }
    }
}

/// Editor for the per-project OPERATING PRINCIPLES (#112): toggle the shipped defaults, add custom
/// ones, Save. The ENABLED principles are woven into every agent's context. Travels with export.
#[component]
pub(super) fn OperatingPrinciplesEditor(project: ProjectView, refresh: Signal<u32>) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let field = use_field(&project.id, "principles", || {
        project.operating_principles.clone()
    });
    let mut principles = field.text;
    let mut new_text = use_field(&project.id, "new-principle", String::new).text;
    let mut saving = use_signal(|| false);
    let pid = project.id;
    rsx! {
        div { class: "soft-ctx-card",
            p { class: "soft-ctx-title", "Operating principles" }
            p { class: "soft-ctx-sub",
                "How a good engineer works on THIS project (conduct, not the code). Toggle the defaults \
                 or add your own; the enabled ones are woven into every agent's context. Travels with \
                 the project export."
            }
            div { class: "op-list",
                for (i, p) in principles().iter().enumerate() {
                    label {
                        key: "{p.id}",
                        class: if p.enabled { "op-row on" } else { "op-row" },
                        input {
                            r#type: "checkbox",
                            checked: p.enabled,
                            disabled: saving(),
                            onchange: move |_| {
                                let mut v = principles();
                                v[i].enabled = !v[i].enabled;
                                principles.set(v);
                            },
                        }
                        span { class: "op-text", "{p.text}" }
                    }
                }
            }
            div { class: "op-add",
                input {
                    class: "op-add-input",
                    placeholder: "Add a custom principle\u{2026}",
                    value: "{new_text}",
                    disabled: saving(),
                    oninput: move |e| new_text.set(e.value()),
                }
                button {
                    class: "btn-restart",
                    disabled: new_text().trim().is_empty() || saving(),
                    onclick: move |_| {
                        let t = new_text().trim().to_string();
                        if t.is_empty() { return; }
                        let mut v = principles();
                        let id = format!("custom-{}", v.len() + 1);
                        v.push(OperatingPrincipleView { id, text: t, enabled: true });
                        principles.set(v);
                        new_text.set(String::new());
                    },
                    "Add"
                }
            }
            button {
                class: "btn-run",
                disabled: saving(),
                onclick: move |_| {
                    let pid = pid.clone();
                    let list = principles();
                    saving.set(true);
                    let (folder, to, sent) = (app_folder(), pid.clone(), list.clone());
                    save_form(
                        &pid,
                        async move { set_operating_principles(&folder, &to, &sent).await },
                        move |ok| if *ok {
                            field.stored(list.clone());
                            read_again(refresh);
                            crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, "Operating principles saved.");
                        } else {
                            crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, "Could not save the principles.");
                        },
                        move |_| saving.set(false),
                    );
                },
                if saving() { "Saving\u{2026}" } else { "Save principles" }
            }
            NotSavedLine { when: field.is_unsaved() }
        }
    }
}

/// The drag-and-drop WORK HIERARCHY builder (design page, §3): define the project's work-item types
/// and the allowed parent→child nestings. Drag a type onto another type's "children" zone to allow
/// that nesting; toggle design roots; add custom types; Save posts the whole graph. Camerata's own,
/// portable, relationship-aware alternative to GitHub issue types.
#[component]
pub(super) fn HierarchySchemaEditor(project: ProjectView, refresh: Signal<u32>) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let field = use_field(&project.id, "hierarchy", || {
        project.hierarchy_schema.clone()
    });
    let mut schema = field.text;
    let mut dragged = use_signal(String::new);
    let mut new_type = use_signal(String::new);
    let mut saving = use_signal(|| false);
    let pid = project.id;

    rsx! {
        div { class: "soft-ctx-card",
            p { class: "soft-ctx-title", "Work hierarchy" }
            p { class: "soft-ctx-sub",
                "Define your team's work types and which nest under which (an Epic parents Features; a \
                 Feature parents Stories and Defects). Drag a type onto another type's \"children\" to \
                 allow that nesting. Saved per project and travels with the export \u{2014} your own, \
                 more customizable alternative to GitHub issue types."
            }

            // Palette: built-in types (draggable onto a parent; click to (re)add) + custom-type add.
            div { class: "hier-palette",
                for (name , tip) in DEFAULT_TYPE_PALETTE.iter() {
                    span {
                        key: "{name}",
                        class: "hier-chip hier-palette-chip",
                        draggable: "true",
                        title: "{tip}",
                        ondragstart: {
                            let n = name.to_string();
                            move |_| dragged.set(n.clone())
                        },
                        onclick: {
                            let n = name.to_string();
                            move |_| {
                                let mut s = schema();
                                if schema_add_type(&mut s, &n, true) {
                                    schema.set(s);
                                }
                            }
                        },
                        "{name} \u{24d8}"
                    }
                }
            }
            div { class: "hier-add",
                input {
                    class: "op-add-input",
                    placeholder: "Add a custom type\u{2026}",
                    value: "{new_type}",
                    disabled: saving(),
                    oninput: move |e| new_type.set(e.value()),
                }
                button {
                    class: "btn-restart",
                    disabled: new_type().trim().is_empty() || saving(),
                    onclick: move |_| {
                        let t = new_type().trim().to_string();
                        let mut s = schema();
                        if schema_add_type(&mut s, &t, false) {
                            schema.set(s);
                        }
                        new_type.set(String::new());
                    },
                    "Add type"
                }
            }

            // One card per type: draggable name chip, design-root toggle, remove, and a children
            // drop zone showing the allowed child types (each removable).
            div { class: "hier-types",
                for t in schema().types.iter() {
                    div { key: "{t.name}", class: "hier-type-card",
                        div { class: "hier-type-head",
                            span {
                                class: "hier-chip",
                                draggable: "true",
                                ondragstart: {
                                    let n = t.name.clone();
                                    move |_| dragged.set(n.clone())
                                },
                                "{t.name}"
                            }
                            label { class: "hier-root-toggle",
                                input {
                                    r#type: "checkbox",
                                    checked: t.is_design_root,
                                    onchange: {
                                        let n = t.name.clone();
                                        move |_| {
                                            let mut s = schema();
                                            schema_toggle_root(&mut s, &n);
                                            schema.set(s);
                                        }
                                    },
                                }
                                "design root"
                            }
                            button {
                                class: "hier-remove",
                                onclick: {
                                    let n = t.name.clone();
                                    move |_| {
                                        let mut s = schema();
                                        schema_remove_type(&mut s, &n);
                                        schema.set(s);
                                    }
                                },
                                "\u{2715}"
                            }
                        }
                        div {
                            class: "hier-children",
                            ondragover: move |evt| evt.prevent_default(),
                            ondrop: {
                                let parent = t.name.clone();
                                move |evt| {
                                    evt.prevent_default();
                                    let child = dragged();
                                    if child.is_empty() {
                                        return;
                                    }
                                    let mut s = schema();
                                    let known = DEFAULT_TYPE_PALETTE.iter().any(|(n, _)| *n == child);
                                    let _ = schema_add_type(&mut s, &child, known);
                                    match schema_add_relation(&mut s, &parent, &child) {
                                        Ok(()) => schema.set(s),
                                        Err(reason) => crate::toast::push_toast(
                                            toasts,
                                            crate::toast::ToastKind::Error,
                                            reason,
                                        ),
                                    }
                                }
                            },
                            span { class: "hier-children-label", "children:" }
                            for r in schema().relations.iter().filter(|r| r.parent == t.name) {
                                span { key: "{r.child}", class: "hier-chip hier-child-chip",
                                    "{r.child}"
                                    button {
                                        class: "hier-chip-x",
                                        onclick: {
                                            let (p, c) = (r.parent.clone(), r.child.clone());
                                            move |_| {
                                                let mut s = schema();
                                                schema_remove_relation(&mut s, &p, &c);
                                                schema.set(s);
                                            }
                                        },
                                        "\u{2715}"
                                    }
                                }
                            }
                            span { class: "hier-drop-hint", "drop a type here" }
                        }
                    }
                }
            }

            button {
                class: "btn-run",
                disabled: saving(),
                onclick: move |_| {
                    let pid = pid.clone();
                    let s = schema();
                    saving.set(true);
                    let (folder, to, sent) = (app_folder(), pid.clone(), s.clone());
                    save_form(
                        &pid,
                        async move { set_hierarchy_schema(&folder, &to, &sent).await },
                        move |ok| if *ok {
                            field.stored(s.clone());
                            read_again(refresh);
                            crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, "Hierarchy saved.");
                        } else {
                            crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, "Could not save the hierarchy.");
                        },
                        move |_| saving.set(false),
                    );
                },
                if saving() { "Saving\u{2026}" } else { "Save hierarchy" }
            }
            NotSavedLine { when: field.is_unsaved() }
        }
    }
}

/// A change of a learning that was sent and that the list does not show yet.
#[derive(Clone, PartialEq)]
struct SentLearning {
    entry: String,
    text: String,
    kind: String,
    /// The server took it. The next list has it.
    is_stored: bool,
}

/// Editor for the per-project PROJECT MEMORY (#112, Layer 3): review proposed entries (Approve /
/// Delete), manage approved/archived ones, and add learnings. Approved entries feed grounding;
/// everything travels with the project export.
#[component]
pub(super) fn MemoryEditor(project: ProjectView, refresh: Signal<u32>) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let new_field = use_field(&project.id, "new-learning", String::new);
    let mut new_text = new_field.text;
    let mut new_kind = use_field(&project.id, "new-learning-kind", || "decision".to_string()).text;
    let busy = use_signal(|| false);
    // View/edit modal: Some(entry-id) while open, with the working draft text + kind.
    let mut edit_id = use_field(&project.id, "edited-learning", || None::<String>).text;
    let mut edit_text = use_field(&project.id, "edited-learning-text", String::new).text;
    let mut edit_kind = use_field(&project.id, "edited-learning-kind", || {
        "decision".to_string()
    })
    .text;
    // An entry that is opened again during its save shows what was sent: with the text of before in
    // it, a second Save would put that back.
    let mut sent = use_field(&project.id, "sent-learnings", Vec::<SentLearning>::new).text;
    let listed = project.memory.clone();
    use_effect(use_reactive!(|listed| {
        let _ = listed;
        if sent.peek().iter().any(|change| change.is_stored) {
            sent.write().retain(|change| !change.is_stored);
        }
    }));
    let pid = project.id.clone();
    let pid_modal = project.id.clone();

    // Proposed (review me) first, then approved, then archived.
    let mut entries = project.memory;
    let rank = |s: &str| match s {
        "proposed" => 0,
        "approved" => 1,
        _ => 2,
    };
    entries.sort_by_key(|m| rank(&m.status));
    let proposed_count = entries.iter().filter(|m| m.status == "proposed").count();

    rsx! {
        div { class: "soft-ctx-card",
            p { class: "soft-ctx-title",
                "Project memory"
                if proposed_count > 0 {
                    span { class: "mem-badge", "{proposed_count} to review" }
                }
            }
            p { class: "soft-ctx-sub",
                "Durable learnings (decisions, patterns, gotchas, constraints) that carry across runs. \
                 Approved entries feed every agent's context; agents propose, you curate. Travels with \
                 the project export."
            }
            if entries.is_empty() {
                p { class: "soft-ctx-sub mem-empty",
                    "No memory yet. Add a learning below; agents will also propose them as they work."
                }
            }
            div { class: "mem-list",
                for m in entries.iter() {
                    {
                        let (id_app, eid_app) = (pid.clone(), m.id.clone());
                        let (id_arc, eid_arc) = (pid.clone(), m.id.clone());
                        let (id_del, eid_del) = (pid.clone(), m.id.clone());
                        let (open_text, open_kind, open_eid) = (m.text.clone(), m.kind.clone(), m.id.clone());
                        let approved = m.status == "approved";
                        rsx! {
                            div { key: "{m.id}", class: "mem-row mem-{m.status}",
                                div {
                                    class: "mem-row-main mem-clickable",
                                    "data-control": LEARNING,
                                    title: "Click to view / edit",
                                    onclick: move |_| {
                                        let newer = sent.peek().iter().rfind(|c| c.entry == open_eid).cloned();
                                        let (text, kind) = newer.map_or_else(
                                            || (open_text.clone(), open_kind.clone()),
                                            |change| (change.text, change.kind),
                                        );
                                        edit_text.set(text);
                                        edit_kind.set(kind);
                                        edit_id.set(Some(open_eid.clone()));
                                    },
                                    span { class: "mem-kind", "{m.kind}" }
                                    span { class: "mem-text", "{m.text}" }
                                    if !m.source.is_empty() {
                                        span { class: "mem-src", "{m.source}" }
                                    }
                                }
                                div { class: "mem-actions",
                                    if !approved {
                                        button {
                                            class: "mem-btn",
                                            disabled: busy(),
                                            onclick: move |_| run_mem_action(app_folder(), id_app.clone(), eid_app.clone(), MemAction::Approve, busy, refresh, toasts),
                                            "Approve"
                                        }
                                    }
                                    if approved {
                                        button {
                                            class: "mem-btn",
                                            disabled: busy(),
                                            onclick: move |_| run_mem_action(app_folder(), id_arc.clone(), eid_arc.clone(), MemAction::Archive, busy, refresh, toasts),
                                            "Archive"
                                        }
                                    }
                                    button {
                                        class: "mem-btn mem-del",
                                        disabled: busy(),
                                        onclick: move |_| run_mem_action(app_folder(), id_del.clone(), eid_del.clone(), MemAction::Delete, busy, refresh, toasts),
                                        "Delete"
                                    }
                                }
                            }
                        }
                    }
                }
            }
            div { class: "mem-add",
                select {
                    class: "mem-kind-select",
                    disabled: busy(),
                    value: "{new_kind}",
                    onchange: move |e| new_kind.set(e.value()),
                    option { value: "decision", "decision" }
                    option { value: "pattern", "pattern" }
                    option { value: "gotcha", "gotcha" }
                    option { value: "constraint", "constraint" }
                }
                input {
                    class: "op-add-input",
                    placeholder: "Add a learning\u{2026}",
                    value: "{new_text}",
                    disabled: busy(),
                    oninput: move |e| new_text.set(e.value()),
                }
                button {
                    class: "btn-restart",
                    disabled: new_text().trim().is_empty() || busy(),
                    onclick: move |_| {
                        let id = pid.clone();
                        let t = new_text();
                        let k = new_kind();
                        if t.trim().is_empty() { return; }
                        let mut busy = busy;
                        busy.set(true);
                        let (folder, to, sent) = (app_folder(), id.clone(), t.clone());
                        save_form(
                            &id,
                            async move { add_memory_entry(&folder, &to, &k, &sent).await },
                            move |ok| if *ok {
                                new_field.stored_as(&t, String::new());
                                read_again(refresh);
                                crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, "Added to project memory.");
                            } else {
                                crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, "Could not add the entry.");
                            },
                            move |_| busy.set(false),
                        );
                    },
                    "Add"
                }
            }

            // ── View / edit modal ───────────────────────────────────────────
            if let Some(eid) = edit_id() {
                div {
                    class: "rule-modal-overlay",
                    onclick: move |_| edit_id.set(None),
                    div {
                        class: "rule-modal mem-edit-modal",
                        onclick: move |e| e.stop_propagation(),
                        crate::cockpit::esc::EscLayer { on_close: move |()| edit_id.set(None) }
                        div { class: "rule-modal-head",
                            span { class: "rule-modal-id", "Edit learning" }
                            button { class: "rule-modal-close", onclick: move |_| edit_id.set(None), "\u{2715}" }
                        }
                        select {
                            class: "mem-kind-select",
                            value: "{edit_kind}",
                            onchange: move |e| edit_kind.set(e.value()),
                            option { value: "decision", "decision" }
                            option { value: "pattern", "pattern" }
                            option { value: "gotcha", "gotcha" }
                            option { value: "constraint", "constraint" }
                        }
                        textarea {
                            class: "mem-edit-text",
                            "data-control": EDITED_LEARNING,
                            rows: 8,
                            value: "{edit_text}",
                            oninput: move |e| edit_text.set(e.value()),
                        }
                        div { class: "mem-edit-actions",
                            button {
                                class: "btn-run",
                                "data-control": SAVE_LEARNING,
                                disabled: edit_text().trim().is_empty(),
                                onclick: move |_| {
                                    let id = pid_modal.clone();
                                    let eid = eid.clone();
                                    let t = edit_text();
                                    let k = edit_kind();
                                    let (folder, to, of) = (app_folder(), id.clone(), eid.clone());
                                    let change = SentLearning {
                                        entry: eid.clone(),
                                        text: t.clone(),
                                        kind: k.clone(),
                                        is_stored: false,
                                    };
                                    sent.write().push(change.clone());
                                    save_form(
                                        &id,
                                        async move { save_memory_edit(&folder, &to, &of, &k, &t).await },
                                        move |ok| {
                                            let (mut edit_id, mut sent) = (edit_id, sent);
                                            let at = sent.peek().iter().position(|c| *c == change);
                                            if let Some(at) = at {
                                                if *ok {
                                                    sent.write()[at].is_stored = true;
                                                } else {
                                                    sent.write().remove(at);
                                                }
                                            }
                                            if !ok {
                                                crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, "Could not save the entry.");
                                                return;
                                            }
                                            let holds_it = *edit_text.peek() == change.text
                                                && *edit_kind.peek() == change.kind;
                                            if edit_id.peek().as_ref() != Some(&eid) {
                                                // Another entry is open by now, or none.
                                            } else if holds_it {
                                                edit_id.set(None);
                                            } else {
                                                crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, TYPED_SINCE);
                                            }
                                            read_again(refresh);
                                        },
                                        |_| {},
                                    );
                                },
                                "Save"
                            }
                            button {
                                class: "mem-btn",
                                "data-control": CANCEL_LEARNING,
                                onclick: move |_| edit_id.set(None),
                                "Cancel"
                            }
                        }
                    }
                }
            }
        }
    }
}
