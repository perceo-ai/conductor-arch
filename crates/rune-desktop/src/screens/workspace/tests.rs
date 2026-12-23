//! The workspace screen as a whole. Each panel's own tests are beside it in
//! `panels/`.

use super::panels::Panel;
use super::panels::tests::{Store, WORKSPACE, open};
use crate::domain::text;

#[test]
fn a_workspace_opens_on_its_panels_dark_and_light() {
    for (dark, mode) in [(true, "dark"), (false, "light")] {
        let (mut harness, _) = open(Store::busy(), Panel::Summary, dark);
        assert!(harness.snapshot(&format!("workspace-{mode}")).exists());
        let tree = harness.dump_tree("workspace");
        assert!(tree.find("workspace-panels").is_some());
        assert!(harness.has_text(&text::workspace_title(WORKSPACE)));
        harness.assert_accessible();
    }
}
