import { For, Show, createMemo, createSignal, onCleanup } from "solid-js";
import {
  RAIL_MIN_USER_MESSAGES,
  activeTickIndex,
  railTicks,
  type RailTick,
  type UserMark,
} from "@/lib/messageRail";

/**
 * A thin strip beside the chat's scrollbar with one tick per user message,
 * placed by where the message sits in the conversation. The tick for the part
 * in view is highlighted; hovering (or focusing) one previews the message, and
 * clicking jumps to it — through the timeline, so a message that is not
 * rendered, or not even loaded yet, is fetched and scrolled to.
 *
 * Mouse: the whole strip is the target and the nearest tick wins, because ticks
 * a few pixels apart are too small to aim at. Keyboard: the strip is one tab
 * stop (the active tick); arrows move between ticks, Home/End go to the ends,
 * Enter jumps.
 */
export function MessageRail(props: {
  marks: readonly UserMark[];
  total: number;
  activeMarkId: string | null;
  onJump: (markId: string, position: number) => void;
}) {
  let railRef: HTMLDivElement | undefined;
  const buttons: HTMLButtonElement[] = [];
  const [height, setHeight] = createSignal(0);
  const [hovered, setHovered] = createSignal<number | null>(null);
  const [focused, setFocused] = createSignal<number | null>(null);

  // The rail mounts and unmounts as the chat crosses the message threshold, so
  // it is measured from its own ref rather than once on mount.
  function attachRail(el: HTMLDivElement) {
    railRef = el;
    setHeight(el.clientHeight);
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => setHeight(el.clientHeight));
    observer.observe(el);
    onCleanup(() => observer.disconnect());
  }

  const visible = () => props.marks.length >= RAIL_MIN_USER_MESSAGES;
  const ticks = createMemo<RailTick[]>(() =>
    visible() ? railTicks(props.marks, props.total, height()) : [],
  );
  const active = createMemo(() => activeTickIndex(ticks(), props.marks, props.activeMarkId));
  // One tab stop: the active tick, or the newest when nothing is active yet.
  const tabStop = () => {
    const f = focused();
    if (f != null && f < ticks().length) return f;
    return active() >= 0 ? active() : ticks().length - 1;
  };
  const previewIndex = () => hovered() ?? focused();
  const preview = () => {
    const i = previewIndex();
    return i == null ? undefined : ticks()[i];
  };

  function nearestTick(clientY: number): number | null {
    const list = ticks();
    if (!railRef || list.length === 0) return null;
    const y = clientY - railRef.getBoundingClientRect().top;
    let best = 0;
    for (let i = 1; i < list.length; i++) {
      if (Math.abs(list[i].y - y) < Math.abs(list[best].y - y)) best = i;
      else if (list[i].y > y) break;
    }
    return best;
  }

  function jump(index: number) {
    const tick = ticks()[index];
    if (tick) props.onJump(tick.mark.id, tick.mark.position);
  }

  function focusTick(index: number) {
    const list = ticks();
    if (list.length === 0) return;
    const next = Math.max(0, Math.min(list.length - 1, index));
    setFocused(next);
    buttons[next]?.focus();
  }

  function onKeyDown(e: KeyboardEvent) {
    const current = focused() ?? tabStop();
    let next: number | null = null;
    if (e.key === "ArrowUp" || e.key === "ArrowLeft") next = current - 1;
    else if (e.key === "ArrowDown" || e.key === "ArrowRight") next = current + 1;
    else if (e.key === "Home") next = 0;
    else if (e.key === "End") next = ticks().length - 1;
    if (next == null) return;
    e.preventDefault();
    focusTick(next);
  }

  function label(tick: RailTick): string {
    const more = tick.count > 1 ? ` (and ${tick.count - 1} more)` : "";
    return `Message ${tick.index + 1} of ${props.marks.length}: ${tick.mark.preview}${more}`;
  }

  return (
    <Show when={visible()}>
      <div
        class="chat-message-rail"
        ref={attachRail}
        role="toolbar"
        aria-orientation="vertical"
        aria-label="Jump to a message"
        onMouseMove={(e) => setHovered(nearestTick(e.clientY))}
        onMouseLeave={() => setHovered(null)}
        onClick={(e) => {
          // Keyboard activation lands on the focused tick's own handler.
          if (e.detail === 0) return;
          const index = nearestTick(e.clientY);
          if (index != null) jump(index);
        }}
        onKeyDown={onKeyDown}
      >
        <For each={ticks()}>
          {(tick, i) => (
            <button
              ref={(el) => (buttons[i()] = el)}
              type="button"
              class="chat-message-rail-tick"
              classList={{
                "chat-message-rail-tick-active": i() === active(),
                "chat-message-rail-tick-hover": i() === previewIndex(),
              }}
              style={{ top: `${tick.y}px` }}
              tabIndex={i() === tabStop() ? 0 : -1}
              aria-label={label(tick)}
              aria-current={i() === active() ? "location" : undefined}
              onFocus={() => setFocused(i())}
              onBlur={() => setFocused(null)}
              onClick={(e) => {
                if (e.detail !== 0) return;
                e.stopPropagation();
                jump(i());
              }}
            />
          )}
        </For>
        <Show when={preview()}>
          {(tick) => (
            <div class="chat-message-rail-preview" style={{ top: `${tick().y}px` }} aria-hidden="true">
              <span class="chat-message-rail-preview-text">{tick().mark.preview || "(empty message)"}</span>
              <Show when={tick().count > 1}>
                <span class="chat-message-rail-preview-more">+{tick().count - 1} more nearby</span>
              </Show>
            </div>
          )}
        </Show>
      </div>
    </Show>
  );
}
