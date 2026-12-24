import { For, Match, Switch } from "solid-js";
import Icon from "@/components/Icon";
import { changeCount, type WatchDigest } from "@/lib/archductorWatch";

// A daemon-posted "[Archductor watch]" message, as a compact card rather than
// the raw text the agent reads. See lib/archductorWatch.ts for the shapes.
export function WatchCard(props: { digest: WatchDigest; id: string; rowRef?: (el: HTMLElement) => void }) {
  const headline = () => {
    const digest = props.digest;
    if (digest.kind === "changes") return { title: "Watch update", detail: changeCount(digest.changes.length) };
    if (digest.kind === "targets" || digest.kind === "none") return { title: "Targets changed", detail: "" };
    return { title: "Watch update", detail: "" };
  };
  return (
    <div class="arch-watch-row" ref={props.rowRef} data-row-id={props.id}>
      <div class="arch-watch-card">
        <div class="arch-watch-head">
          <Icon name="radar" />
          <b>{headline().title}</b>
          {headline().detail ? <span>· {headline().detail}</span> : null}
        </div>
        <Switch>
          <Match when={props.digest.kind === "changes" && props.digest}>
            {(digest) => (
              <ul>
                <For each={(digest() as Extract<WatchDigest, { kind: "changes" }>).changes}>
                  {(change) => (
                    <li>
                      <span class={`arch-dot ${change.tone}`} />
                      <b>{change.workspace}</b>
                      <span class="muted">· {change.title ?? `chat #${change.threadId}`}</span>
                      <span>{change.what}</span>
                    </li>
                  )}
                </For>
              </ul>
            )}
          </Match>
          <Match when={props.digest.kind === "targets" && props.digest}>
            {(digest) => (
              <ul>
                <For each={(digest() as Extract<WatchDigest, { kind: "targets" }>).targets}>
                  {(target) => (
                    <li>
                      <span class="arch-dot" />
                      <span>{target}</span>
                    </li>
                  )}
                </For>
              </ul>
            )}
          </Match>
          <Match when={props.digest.kind === "none"}>
            <div class="arch-watch-text">No longer monitoring anything.</div>
          </Match>
          <Match when={props.digest.kind === "text" && props.digest}>
            {(digest) => (
              <div class="arch-watch-text">{(digest() as Extract<WatchDigest, { kind: "text" }>).text}</div>
            )}
          </Match>
        </Switch>
      </div>
    </div>
  );
}
