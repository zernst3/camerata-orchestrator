//! A tool whose code hands all arguments to code that is not read. What it does with them before
//! that is compared all the same: `client.save(args.harbour.trim(), args)`.

use super::super::fits::misfits;
use super::super::form::{Described, Need, Run};
use super::{Comparison, Difference, Kind};
use crate::client_server::Place;

/// Whether the code gets to `place` with the arguments as the model gave them.
fn is_before(run: &Run, place: &Place) -> bool {
    let handed = run.handed.as_ref().filter(|_| run.lost.is_some());
    handed.is_some_and(|until| {
        until.file == place.file && until.line <= place.line && place.end_line <= until.end_line
    })
}

impl<'a> Comparison<'a> {
    /// The faults that nothing out of sight can undo. `false`: there is none.
    pub(super) fn before_it_goes_out(
        &mut self,
        tool: &'a Described,
        same_name: &[&Described],
        runs: &[&'a Run],
    ) -> bool {
        let is_plain = |d: &&Described| d.fields.whole && d.changed.is_none() && d.added.is_empty();
        if !same_name.iter().all(is_plain) {
            return false;
        }
        let known = self.found.differences.len();
        for run in runs {
            for (field, read) in &run.reads {
                let is_sure = read.need == Need::Needed
                    && read.instead_of.is_none()
                    && is_before(run, &read.place);
                let has = |d: &&Described| d.fields.needed.contains_key(field);
                if !is_sure || same_name.iter().any(has) {
                    continue;
                }
                self.fault(
                    tool,
                    &read.place,
                    Kind::FieldNotDescribed {
                        field: field.clone(),
                        has_default: false,
                        described_instead: None,
                    },
                );
            }
        }
        for misfit in misfits(same_name, runs) {
            let is_sure = misfit.unless.is_none();
            if is_sure && runs.iter().any(|run| is_before(run, &misfit.place)) {
                self.fault(tool, &misfit.place, misfit.kind);
            }
        }
        self.found.differences.len() > known
    }

    fn fault(&mut self, tool: &Described, run: &Place, kind: Kind) {
        let difference = Difference {
            tool: tool.name.clone(),
            kind,
            described: tool.place.clone(),
            run: run.clone(),
        };
        self.difference(difference, false);
    }
}
