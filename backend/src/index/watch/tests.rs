use super::Changes;
use notify::{Event, EventKind};
use std::path::Path;

#[test]
fn directory_events_cover_descendants_until_an_unscoped_event_invalidates_everything() {
    let mut changes = Changes::default();
    let event = Event::new(EventKind::Any).add_path("src".into());
    changes.record(Ok(event));

    assert!(changes.includes(Path::new("src/nested/lib.rs")));
    assert!(!changes.includes(Path::new("src2/lib.rs")));

    changes.record(Ok(Event::new(EventKind::Any)));
    assert!(changes.includes(Path::new("src2/lib.rs")));
}
