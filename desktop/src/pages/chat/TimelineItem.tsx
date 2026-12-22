import { For, Match, Show, Switch, createSignal } from "solid-js";
import type { JSX } from "solid-js";
import type {
  ArchcarProjectionItem,
} from "@/bridge/protocol";
import ChatImages from "./ChatImages";
import Diff from "@/components/Diff";
import Icon from "@/components/Icon";
import type { IconName } from "@/components/Icon";
import { renderMarkdown, renderMarkdownWithInlineFileChips } from "@/lib/markdown";
import { ansiToHtml } from "@/lib/ansi";
import { openableChipPath } from "@/lib/fileChip";
import { openFileInCenter } from "@/pages/openFileBridge";
import { TurnForkAction } from "./MessageActions";
import { WatchCard } from "./WatchCard";
import { parseWatchDigest } from "@/lib/archductorWatch";
import {
  formatActionCount,
  formatReasoningText,
  carriesSubagentWork,
  delegationVerbChip,
  inlineEventVerbChip,
  isDiffCard,
  isInlineEventClass,
  isSubagentAction,
  isTerminalCard,
  stripArchductorMetadata,
  stripSubagentFraming,
} from "@/lib/chatFormat";
import { NESTED_WINDOW_SIZE, NESTED_WINDOW_STEP, showsRunning, timelineWindow } from "@/lib/timeline";

// One row of the chat timeline. The projection built in core decides which
// shape a row takes; this module owns how each shape renders.
/** Called with a row's root element so the virtualized timeline can measure it. */
type RowRef = (el: HTMLElement) => void;

/** Whether a row renders as an inline tool/command chip rather than as prose. */
export function isInlineRowClass(renderClass: string): boolean {
  return renderClass !== "user_chat" && renderClass !== "assistant_chat" && renderClass !== "reasoning_card";
}

function UserBubble(props: {
  id: string;
  body: string;
  threadId: number;
  workspace: string;
  files: readonly string[];
  rowRef?: RowRef;
}) {
  // An Archductor's chat receives daemon-posted watch digests as user
  // messages; they read as a compact card, not as something the person said.
  const digest = () => parseWatchDigest(stripArchductorMetadata(props.body));
  return (
    <Show
      when={digest()}
      fallback={
    <div class="chat-user-row" ref={props.rowRef} data-row-id={props.id}>
      <div
        class="chat-user-bubble markdown-body"
        // A chip in a sent message opens the file it stands for, the same way
        // the composer's chips do — the message is the only record of what was
        // attached, so it has to be the way back to it.
        onClick={(e) => {
          const path = openableChipPath(e.target);
          if (path) openFileInCenter(props.workspace, path);
        }}
        innerHTML={renderMarkdownWithInlineFileChips(stripArchductorMetadata(props.body), {
          threadId: props.threadId,
          files: props.files,
        })}
      />
    </div>
      }
    >
      {(parsed) => <WatchCard digest={parsed()} id={props.id} rowRef={props.rowRef} />}
    </Show>
  );
}

/** Not a projected class: the icon key for a card that delegated to a subagent. */
const DELEGATION_RENDER_CLASS = "delegation_card";

export function eventIcon(renderClass: string): IconName {
  if (renderClass === "command_card" || renderClass === "process_card" || renderClass === "background_card")
    return "terminal";
  if (renderClass === "file_card") return "file-text";
  if (renderClass === "diff_card") return "git-compare";
  if (renderClass === "reasoning_card") return "brain";
  if (renderClass === "skill_card" || renderClass === "tool_card" || renderClass === "plugin_card") return "wrench";
  if (renderClass === "hook_feedback_card") return "alert";
  if (renderClass === "subagent_card" || renderClass === "nested_transcript_card") return "bolt";
  if (renderClass === DELEGATION_RENDER_CLASS) return "users";
  return "wrench";
}

// Inline "chip-card" event — GTK's inline_event_widget: a flat row of expander +
// verb (action label) + a small monospace content chip (the command/filename),
// with the body revealed only on expand. No category badge; the row carries no
// card chrome of its own. Bodies stay collapsed until the user asks for them.
//
// A card that spawned a subagent carries the subagent's own rows. They expand
// with the card, above its report; while it runs, the header shows the latest
// thing the subagent did so the work is visible without opening it, and how
// many actions it has taken. An open card mounts only the newest rows.
function InlineCard(props: {
  item: ArchcarProjectionItem;
  running: boolean;
  threadId: number;
  nested: ArchcarProjectionItem[];
  renderNested: (item: ArchcarProjectionItem) => JSX.Element;
  rowRef?: RowRef;
}) {
  // null until someone clicks: a delegation card opens itself, every other card
  // stays shut. A click pins the choice either way.
  const [toggled, setToggled] = createSignal<boolean | null>(null);
  const [nestedCount, setNestedCount] = createSignal(NESTED_WINDOW_SIZE);
  const nestedWindow = () => timelineWindow(props.nested, nestedCount());
  const delegation = () => carriesSubagentWork(props.nested);
  const open = () => toggled() ?? delegation();
  const setOpen = (next: (previous: boolean) => boolean) => setToggled(next(open()));
  const parsed = () =>
    delegation()
      ? delegationVerbChip(props.item.title)
      : inlineEventVerbChip(props.item.render_class, props.item.title);
  const verb = () => parsed().verb;
  const chip = () => parsed().chip;
  const hasNested = () => props.nested.length > 0;
  const hasBody = () => props.item.body.trim().length > 0 || hasNested();
  const actionCount = () => props.nested.filter(isSubagentAction).length;
  const latest = () => {
    if (!props.running || open()) return null;
    // The newest action, not the newest prose: "Ran rg …" says what the
    // subagent is doing, a sentence of its narration does not fit a header.
    const last = props.nested.findLast(
      (child) => isInlineEventClass(child.render_class) && child.render_class !== "nested_transcript_card",
    );
    if (!last) return null;
    const step = inlineEventVerbChip(last.render_class, last.title);
    return `${step.verb} ${step.chip}`.trim();
  };
  return (
    <div
      class="chat-inline-event"
      ref={props.rowRef}
      data-row-id={props.item.id}
      classList={{
        "chat-inline-event-failed": props.item.status === "failed",
        "chat-inline-event-running": props.running,
        "chat-inline-event-delegation": delegation()
      }}
    >
      <div class="chat-inline-event-header">
        <button
          class="chat-inline-event-expander"
          title={hasBody() ? "Show details" : undefined}
          disabled={!hasBody()}
          onClick={() => setOpen((o) => !o)}
        >
          <Show when={hasBody()} fallback={<span class="chat-inline-event-dot" />}>
            <span class="chat-inline-event-expander-glyph">{open() ? "−" : "+"}</span>
          </Show>
        </button>
        <Icon
          name={delegation() ? eventIcon(DELEGATION_RENDER_CLASS) : eventIcon(props.item.render_class)}
          class="chat-inline-event-icon"
        />
        <span class="chat-inline-event-action">{verb()}</span>
        <Show when={chip()}>
          <span class="chat-inline-event-chip">
            <span class="chat-inline-event-chip-label">{chip()}</span>
          </span>
        </Show>
        {/* A running card has to look like it is running, not merely read as a
            tinted label: mobile spins a circle on the card, the desktop only
            changed the text colour. Sits before the action count and the
            latest-step text so a long step label cannot push it off the row. */}
        <Show when={props.running}>
          <Icon name="loader-circle" class="chat-inline-event-spinner" title="Running" />
        </Show>
        <Show when={actionCount() > 0}>
          <span class="chat-inline-event-count">{formatActionCount(actionCount())}</span>
        </Show>
        <Show when={latest()}>
          {(step) => <span class="chat-inline-event-latest">{step()}</span>}
        </Show>
      </div>
      <Show when={(props.item.images?.length ?? 0) > 0}>
        {/* Outside the expander: the image is what the card is about, and a
            collapsed row would hide the one thing worth looking at. */}
        <ChatImages
          threadId={props.threadId}
          itemId={props.item.id}
          images={props.item.images ?? []}
        />
      </Show>
      <Show when={open() && hasNested()}>
        <div class="chat-inline-event-nested">
          <Show when={nestedWindow().hidden > 0}>
            <button
              class="chat-inline-event-reveal-older"
              onClick={() => setNestedCount((count) => count + NESTED_WINDOW_STEP)}
            >
              Show earlier actions ({nestedWindow().hidden})
            </button>
          </Show>
          <For each={nestedWindow().visible}>{(child) => props.renderNested(child)}</For>
        </div>
      </Show>
      <Show when={open() && props.item.body.trim().length > 0}>
        <Switch fallback={<div class="chat-inline-event-body">{props.item.body}</div>}>
          <Match when={hasNested()}>
            {/* A subagent's report is prose, written for the parent agent. */}
            <div
              class="chat-nested-text markdown-body"
              innerHTML={renderMarkdown(stripSubagentFraming(stripArchductorMetadata(props.item.body)))}
            />
          </Match>
          <Match when={isDiffCard(props.item)}>
            <Diff text={props.item.body} />
          </Match>
          <Match when={isTerminalCard(props.item)}>
            <pre class="chat-inline-event-terminal" innerHTML={ansiToHtml(props.item.body)} />
          </Match>
        </Switch>
      </Show>
    </div>
  );
}

function ReasoningBlock(props: { item: ArchcarProjectionItem; rowRef?: RowRef }) {
  const body = () => formatReasoningText(props.item.body);
  return (
    <section
      class="chat-reasoning-block"
      ref={props.rowRef}
      data-row-id={props.item.id}
      classList={{ "chat-reasoning-block-streaming": props.item.stream_state === "streaming" }}
      aria-label="Agent reasoning"
    >
      <div class="chat-reasoning-text">{body()}</div>
    </section>
  );
}

export function TimelineItem(props: {
  item: ArchcarProjectionItem;
  agentIdle: boolean;
  sessionAlive: boolean;
  threadId: number;
  workspace: string;
  files: readonly string[];
  forkable: boolean;
  /** Rows nested under each card, keyed by the card's id. */
  childrenOf?: ReadonlyMap<string, ArchcarProjectionItem[]>;
  /** Set by the virtualized timeline on top-level rows; nested rows pass none,
   *  since they are measured as part of the card that holds them. */
  rowRef?: RowRef;
}) {
  const cls = () => props.item.render_class;
  const nested = () => props.childrenOf?.get(props.item.id) ?? [];
  const renderNested = (child: ArchcarProjectionItem) => (
    <TimelineItem {...props} item={child} forkable={false} rowRef={undefined} />
  );
  return (
    <Switch
      fallback={
        <InlineCard
          item={props.item}
          threadId={props.threadId}
          running={showsRunning(props.item, { idle: props.agentIdle, sessionAlive: props.sessionAlive })}
          nested={nested()}
          renderNested={renderNested}
          rowRef={props.rowRef}
        />
      }
    >
      <Match when={cls() === "user_chat"}>
        <UserBubble
          id={props.item.id}
          rowRef={props.rowRef}
          body={props.item.body}
          threadId={props.threadId}
          workspace={props.workspace}
          files={props.files}
        />
      </Match>
      <Match when={cls() === "assistant_chat"}>
        {/* Reasoning already marked itself as streaming; agent prose did not,
            so a reply still arriving looked identical to a finished one and new
            text simply appeared. */}
        <div class="chat-agent-turn" ref={props.rowRef} data-row-id={props.item.id}>
          <div class="chat-agent-row">
            <div
              class="chat-agent-text markdown-body"
              classList={{ "chat-stream-active": props.item.stream_state === "streaming" }}
              innerHTML={renderMarkdown(stripArchductorMetadata(props.item.body))}
            />
          </div>
          <Show when={props.forkable && props.item.timeline_seq != null}>
            <TurnForkAction threadId={props.threadId} timelineSeq={props.item.timeline_seq!} />
          </Show>
        </div>
      </Match>
      <Match when={cls() === "reasoning_card"}>
        <ReasoningBlock item={props.item} rowRef={props.rowRef} />
      </Match>
      <Match when={cls() === "nested_transcript_card"}>
        {/* What a subagent said, inside its Agent card. */}
        <div
          class="chat-nested-text markdown-body"
          ref={props.rowRef}
          data-row-id={props.item.id}
          innerHTML={renderMarkdown(stripArchductorMetadata(props.item.body))}
        />
      </Match>
    </Switch>
  );
}
