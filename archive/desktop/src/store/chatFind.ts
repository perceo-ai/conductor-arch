import { createSignal } from "solid-js";

/**
 * Find-in-chat's open/closed state, kept outside the timeline so the keyboard
 * shortcut can reach it: the shortcut is handled once at the app level, and
 * the chat surface may not even be focused when it fires.
 *
 * Only whether the bar is open lives here. The query, the matches and the
 * position within them belong to the thread on screen and are the timeline's.
 */
const [open, setOpen] = createSignal(false);
// Bumped every time the shortcut fires, so pressing it again while the bar is
// already open refocuses and reselects the field, like every other find bar.
const [focusRequest, setFocusRequest] = createSignal(0);

export const chatFindStore = {
  open,
  focusRequest,
  /** Open the bar, or refocus it when it already is. */
  request(): void {
    setOpen(true);
    setFocusRequest((n) => n + 1);
  },
  close(): void {
    setOpen(false);
  },
};
