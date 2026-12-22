//! Reading a room's checklist whole, for the tests' scripted agents.

use camerata_server::ai_audit::agent_finder::room::Room;

/// The whole checklist as the room keeps it. One read stops at the page limit, and the checklist of
/// the shipped rules is longer than one page, so this reads on until nothing is left.
pub fn whole_checklist(room: &Room) -> String {
    let mut text = String::new();
    let mut from = 1;
    loop {
        let page = room
            .read("_camerata/checklist.md", from, usize::MAX)
            .expect("the room holds its checklist");
        text.extend(
            page.text
                .lines()
                .take(page.lines_returned)
                .filter_map(|l| l.split_once('\t'))
                .flat_map(|(_, line)| [line, "\n"]),
        );
        from += page.lines_returned;
        if page.lines_returned == 0 || from > page.total_lines {
            return text;
        }
    }
}
