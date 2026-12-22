// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { createSignal } from "solid-js";
import { render } from "solid-js/web";
import { FindInChat } from "./FindInChat";

let dispose: (() => void) | undefined;
let host: HTMLDivElement | undefined;

const [focusRequest, setFocusRequest] = createSignal(0);

function mount(over: Partial<Parameters<typeof FindInChat>[0]> = {}) {
  const props = {
    query: "needle",
    current: 0,
    total: 3,
    searching: false,
    onQuery: vi.fn(),
    onStep: vi.fn(),
    onClose: vi.fn(),
    ...over,
  };
  host = document.createElement("div");
  document.body.appendChild(host);
  dispose = render(
    () => <FindInChat {...props} focusRequest={focusRequest()} />,
    host,
  );
  return { el: host, props };
}

afterEach(() => {
  dispose?.();
  host?.remove();
  dispose = undefined;
  host = undefined;
  setFocusRequest(0);
});

describe("FindInChat", () => {
  it("says where the reader is in the matches", () => {
    const { el } = mount();
    expect(el.querySelector(".chat-find-count")?.textContent).toBe("1 of 3");
  });

  it("says a search is still reaching back through older history", () => {
    const { el } = mount({ searching: true });
    expect(el.querySelector(".chat-find-count")?.textContent).toBe("1 of 3, searching…");
  });

  it("counts nothing while the field is empty", () => {
    const { el } = mount({ query: "", total: 0, current: -1 });
    expect(el.querySelector(".chat-find-count")).toBeNull();
  });

  it("steps forwards on Enter and backwards on Shift+Enter", () => {
    const { el, props } = mount();
    const input = el.querySelector<HTMLInputElement>(".chat-find-input")!;

    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    expect(props.onStep).toHaveBeenCalledWith(1);

    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", shiftKey: true, bubbles: true }));
    expect(props.onStep).toHaveBeenCalledWith(-1);
  });

  it("closes on Escape and on the close button", () => {
    const { el, props } = mount();
    el.querySelector(".chat-find-input")!
      .dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    el.querySelector<HTMLButtonElement>(".chat-find-close")!.click();
    expect(props.onClose).toHaveBeenCalledTimes(2);
  });

  it("has nothing to step to without matches", () => {
    const { el } = mount({ total: 0, current: -1 });
    for (const button of el.querySelectorAll<HTMLButtonElement>(".chat-find-step")) {
      expect(button.disabled).toBe(true);
    }
  });

  // Pressing the shortcut again while the bar is open should put the caret
  // back in the field with the old term selected, ready to be typed over.
  it("refocuses and selects the field when asked again", () => {
    const { el } = mount();
    const input = el.querySelector<HTMLInputElement>(".chat-find-input")!;
    input.blur();
    const select = vi.spyOn(input, "select");

    setFocusRequest(1);

    expect(document.activeElement).toBe(input);
    expect(select).toHaveBeenCalled();
  });

  it("labels its controls for a screen reader", () => {
    const { el } = mount();
    expect(el.querySelector(".chat-find-input")?.getAttribute("aria-label")).toBe("Find in chat");
    expect(el.querySelector('[aria-label="Next match"]')).toBeTruthy();
    expect(el.querySelector('[aria-label="Previous match"]')).toBeTruthy();
    expect(el.querySelector(".chat-find-count")?.getAttribute("aria-live")).toBe("polite");
  });
});
