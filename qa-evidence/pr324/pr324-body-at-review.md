## Summary

The iOS app listed every workspace, archived ones included. The daemon's inventory snapshot returns all workspaces and the desktop sidebar filters archived ones client-side; iOS now applies the same rule.

## What Changed

- `WorkspacesStore` gains `activeWorkspaces` (status != "archived") and `activeChatThreads` (chats of active workspaces only).
- Repository groups and the "Repository missing" bucket are built from `activeWorkspaces`.
- The Chats tab builds its rows from `activeWorkspaces` / `activeChatThreads`, so chats in archived workspaces no longer appear.
- `workspaces` keeps the full list, so a tapped notification for an archived workspace's chat and workspace transfers still resolve.
- New Swift test `listsHideArchivedWorkspacesAndTheirChats`.

## Why

`get_inventory_snapshot` intentionally includes archived workspaces (the desktop's Archived view needs them); `desktop/src/lib/sidebarWorkspaces.ts` drops them for the sidebar. iOS used the raw list. Checked the other iOS surfaces: the attention queue (`crates/core/src/attention.rs`) and the repository "N active" count (`status = 'active'` in `repository.rs`) are already filtered by the daemon, so no change there.

## User Impact

- Workspaces tab and Chats tab on iOS show only active workspaces, matching the desktop sidebar.
- iOS no longer offers an in-list Restore for archived workspaces; restoring stays on desktop/CLI.
- No CLI or desktop change: both already hide archived workspaces.

## Validation

- `cd ios/ArchcarKit && swift test` (after `cargo build -p archcar -p archductor` for the live-daemon suite): 264 tests passed. New test failed before the fix (missing members), passes after.
- `xcodebuild -project ios/Archductor.xcodeproj -scheme Archductor -destination 'generic/platform=iOS Simulator' build`: BUILD SUCCEEDED.
- Not run: on-device/simulator UI smoke.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

