//! SEAM: the repository and workspace dialogs belong to WP-20, which is in
//! flight. Until it lands, the Dashboard's three buttons that open them go
//! through [`open`], which says so. When WP-20 merges, [`open`] calls its
//! dialogs and the stand-in copy in `strings::dashboard` goes away.

use crate::state::AppState;
use crate::strings::dashboard as copy;
use crate::ui::overlay;
use crate::ui::toast::Toast;

/// A dialog the Dashboard asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dialog {
    AddRepository,
    NewWorkspace { repository: String },
    NewBackgroundTask { repository: String },
}

/// Open `dialog`. The stand-in tells the person where to do it meanwhile.
pub fn open(app: &mut AppState, dialog: &Dialog) {
    let instead = match dialog {
        Dialog::AddRepository => copy::ADD_REPOSITORY_INSTEAD,
        Dialog::NewWorkspace { .. } => copy::NEW_WORKSPACE_INSTEAD,
        Dialog::NewBackgroundTask { .. } => copy::NEW_TASK_INSTEAD,
    };
    overlay::toast(app, Toast::info(copy::NOT_BUILT_YET).detail(instead));
}
