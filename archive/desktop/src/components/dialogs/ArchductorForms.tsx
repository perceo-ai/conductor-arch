import { For, Show, createSignal } from "solid-js";
import { archductorsStore, nav, prefsStore } from "@/store";
import { providersStore } from "@/store/providers";
import Icon from "@/components/Icon";
import {
  EMPTY_SELECTION,
  selectionFromTargets,
  selectionToSpecs,
  selectionToTargets,
  type TargetSelection,
} from "@/lib/archductorTargets";
import { ArchductorTargetPicker } from "./ArchductorTargetPicker";
import { TargetChip } from "@/components/ArchductorChips";

// "New Archductor" and "What should <name> watch?" dialogs.

export interface AgentChoice {
  key: string;
  label: string;
}

/** Fallback when the daemon's agent registry has not loaded (or is empty). */
const FALLBACK_AGENTS: AgentChoice[] = [
  { key: "claude", label: "Claude" },
  { key: "codex", label: "Codex" },
];

/**
 * The agents an Archductor can run on: any managed provider the daemon can
 * launch (Claude, Codex, the ACP agents), from the same registry every other
 * agent picker reads.
 */
export function archductorAgentChoices(): AgentChoice[] {
  const managed = providersStore
    .launchable()
    .filter((provider) => provider.managed && provider.provider_key !== "shell")
    .map((provider) => ({ key: provider.provider_key, label: provider.display_name || provider.provider_key }));
  return managed.length > 0 ? managed : FALLBACK_AGENTS;
}

/** Display name for a provider key ("claude" → "Claude"). */
export function agentLabel(key: string): string {
  const known = providersStore.byKey(key)?.display_name;
  if (known) return known;
  const fallback = FALLBACK_AGENTS.find((agent) => agent.key === key)?.label;
  if (fallback) return fallback;
  return key ? key[0].toUpperCase() + key.slice(1) : "Agent";
}

export function CreateArchductorForm(props: { onDone: () => void }) {
  const agents = archductorAgentChoices();
  const preferred = prefsStore.state.defaultProvider;
  const [name, setName] = createSignal("");
  const [provider, setProvider] = createSignal(
    agents.some((agent) => agent.key === preferred) ? preferred : agents[0].key,
  );
  const [instructions, setInstructions] = createSignal("");
  const [selection, setSelection] = createSignal<TargetSelection>(EMPTY_SELECTION);
  const [picking, setPicking] = createSignal(false);
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);

  async function create() {
    const trimmed = name().trim();
    if (!trimmed || busy()) return;
    setBusy(true);
    setError(null);
    try {
      const created = await archductorsStore.create({
        name: trimmed,
        provider: provider(),
        targets: selectionToSpecs(selection()),
        message: instructions(),
      });
      props.onDone();
      nav.selectArchductor(created.id);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Show
      when={!picking()}
      fallback={
        <ArchductorTargetPicker
          initial={selection()}
          saveLabel="Use these targets"
          onSave={(next) => {
            setSelection(next);
            setPicking(false);
          }}
          onCancel={() => setPicking(false)}
        />
      }
    >
      <div class="dialog-form">
        <label class="dialog-field">
          <span>Name</span>
          <input
            value={name()}
            placeholder="Release Captain"
            onInput={(e) => setName(e.currentTarget.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") void create();
            }}
          />
        </label>
        <div class="dialog-field">
          <span>Agent</span>
          <div class="arch-seg" role="radiogroup" aria-label="Agent">
            <For each={agents}>
              {(agent) => (
                <button
                  type="button"
                  role="radio"
                  aria-checked={provider() === agent.key ? "true" : "false"}
                  classList={{ on: provider() === agent.key }}
                  onClick={() => setProvider(agent.key)}
                >
                  {agent.label}
                </button>
              )}
            </For>
          </div>
        </div>
        <label class="dialog-field">
          <span>Standing instructions</span>
          <textarea
            rows={3}
            value={instructions()}
            placeholder="Keep the release lanes moving. Ping me only when something needs a decision."
            onInput={(e) => setInstructions(e.currentTarget.value)}
          />
        </label>
        <span class="dialog-hint">
          Optional. Sent as the first message. An Archductor runs outside every workspace and works through the
          archductor CLI and MCP.
        </span>
        <div class="dialog-field">
          <span>Watch</span>
          <div class="arch-mini-targets">
            <For each={selectionToTargets(selection())}>{(target) => <TargetChip target={target} />}</For>
            <button type="button" class="arch-chip arch-chip-add" onClick={() => setPicking(true)}>
              <Icon name="plus" />
              Choose…
            </button>
          </div>
        </div>
        <span class="dialog-hint">Optional. You can change what it watches at any time.</span>
        <Show when={error()}>
          <div class="dialog-error">{error()}</div>
        </Show>
        <div class="dialog-actions">
          <button type="button" class="ui-button" onClick={props.onDone}>
            Cancel
          </button>
          <button
            type="button"
            class="ui-button ui-button-primary"
            disabled={!name().trim() || busy()}
            onClick={() => void create()}
          >
            {busy() ? "Creating…" : "Create Archductor"}
          </button>
        </div>
      </div>
    </Show>
  );
}

export function ArchductorTargetsForm(props: { id: number; onDone: () => void }) {
  const archductor = () => archductorsStore.byId(props.id);
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  async function save(next: TargetSelection) {
    if (busy()) return;
    setBusy(true);
    setError(null);
    try {
      await archductorsStore.setTargets(props.id, selectionToSpecs(next));
      props.onDone();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Show
      when={archductor()}
      fallback={<div class="dialog-form"><div class="dialog-message">This Archductor no longer exists.</div></div>}
    >
      {(found) => (
        <ArchductorTargetPicker
          initial={selectionFromTargets(found().targets)}
          saveLabel={busy() ? "Saving…" : "Save targets"}
          busy={busy()}
          error={error()}
          onSave={(next) => void save(next)}
          onCancel={props.onDone}
        />
      )}
    </Show>
  );
}
