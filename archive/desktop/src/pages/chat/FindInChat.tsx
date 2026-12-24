import { Show, createEffect, on } from "solid-js";
import { matchCountLabel } from "@/lib/chatSearch";

/**
 * The find bar above the message column.
 *
 * It owns no search state: the timeline searches the thread's projection and
 * places the matches, because it is the thing that knows how to scroll to a
 * row that is not mounted. This is the field, the count and the two steppers.
 */
export function FindInChat(props: {
  query: string;
  current: number;
  total: number;
  /** Still widening the projection to cover older history. */
  searching: boolean;
  focusRequest: number;
  onQuery: (value: string) => void;
  onStep: (delta: number) => void;
  onClose: () => void;
}) {
  let inputRef: HTMLInputElement | undefined;

  createEffect(
    on(
      () => props.focusRequest,
      () => {
        inputRef?.focus();
        inputRef?.select();
      },
    ),
  );

  function onKeyDown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      props.onClose();
      return;
    }
    if (e.key === "Enter") {
      e.preventDefault();
      props.onStep(e.shiftKey ? -1 : 1);
    }
  }

  const empty = () => props.query.trim().length === 0;

  return (
    <div class="chat-find" role="search" onKeyDown={onKeyDown}>
      <input
        ref={inputRef}
        class="chat-find-input"
        type="search"
        placeholder="Find in chat"
        aria-label="Find in chat"
        value={props.query}
        onInput={(e) => props.onQuery(e.currentTarget.value)}
      />
      <Show when={!empty()}>
        <span class="chat-find-count" aria-live="polite">
          {matchCountLabel(props.current, props.total, props.searching)}
        </span>
      </Show>
      <button
        class="chat-find-step"
        type="button"
        aria-label="Previous match"
        disabled={props.total === 0}
        onClick={() => props.onStep(-1)}
      >
        ↑
      </button>
      <button
        class="chat-find-step"
        type="button"
        aria-label="Next match"
        disabled={props.total === 0}
        onClick={() => props.onStep(1)}
      >
        ↓
      </button>
      <button class="chat-find-close" type="button" aria-label="Close find" onClick={props.onClose}>
        ✕
      </button>
    </div>
  );
}
