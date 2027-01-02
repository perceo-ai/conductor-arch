//! Exercise the workspace open boundary with the shipping library.

use archductor_rune::os::host::{Host, OpenBoundaryError};
use std::{fs, io};

fn open_workspace_file(name: &str) -> io::Result<Result<(), OpenBoundaryError>> {
    let workspace = std::env::temp_dir().join(format!("rune-boundary-{}", std::process::id()));
    fs::create_dir(&workspace)?;
    let file = workspace.join(name);
    fs::write(&file, b"workspace content")?;
    let result = Host::system().open_path_inside(&workspace, &file);
    fs::remove_dir_all(workspace)?;
    Ok(result)
}

#[cfg(not(target_os = "macos"))]
#[test]
fn opening_a_workspace_file_is_refused_on_this_platform() -> io::Result<()> {
    let result = open_workspace_file("inside.pdf")?;
    assert_eq!(
        result,
        Err(OpenBoundaryError::System(
            "opening a 17-byte pdf workspace file in the default app is only supported on macOS"
                .to_owned()
        ))
    );
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn opening_a_workspace_file_reaches_nsworkspace() -> io::Result<()> {
    let result = open_workspace_file("inside.txt")?;
    // A runner without a GUI session may refuse the request at NSWorkspace.
    if result.is_err() {
        assert_eq!(
            result,
            Err(OpenBoundaryError::System(
                "no app opened the temporary copy".to_owned()
            ))
        );
    }
    Ok(())
}
