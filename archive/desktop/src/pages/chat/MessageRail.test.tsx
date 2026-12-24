// @vitest-environment jsdom
import { afterAll, afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { render } from "solid-js/web";
import { createSignal } from "solid-js";
import { MessageRail } from "./MessageRail";
import type { UserMark } from "@/lib/messageRail";

// jsdom does no layout; give the rail a height so ticks have somewhere to go.
const clientHeight = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "clientHeight");
beforeAll(() => {
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 400 });
});
afterAll(() => {
  if (clientHeight) Object.defineProperty(HTMLElement.prototype, "clientHeight", clientHeight);
});

let dispose: (() => void) | undefined;
let host: HTMLDivElement | undefined;
afterEach(() => {
  dispose?.();
  host?.remove();
});

function marks(n: number): UserMark[] {
  return Array.from({ length: n }, (_, i) => ({ id: `u${i}`, position: i * 10, preview: `question ${i}` }));
}

function mount(list: UserMark[], activeMarkId: string | null = null) {
  const onJump = vi.fn();
  const [active, setActive] = createSignal(activeMarkId);
  host = document.createElement("div");
  document.body.appendChild(host);
  dispose = render(
    () => <MessageRail marks={list} total={list.length * 10} activeMarkId={active()} onJump={onJump} />,
    host,
  );
  return { el: host, onJump, setActive };
}

const ticks = (el: HTMLElement) => [...el.querySelectorAll<HTMLButtonElement>(".chat-message-rail-tick")];

describe("MessageRail", () => {
  it("stays hidden on a chat with only a few user messages", () => {
    const { el } = mount(marks(3));
    expect(el.querySelector(".chat-message-rail")).toBeNull();
  });

  it("draws one labelled tick per user message and highlights the active one", () => {
    const { el, setActive } = mount(marks(6), "u2");
    const list = ticks(el);
    expect(list).toHaveLength(6);
    expect(list[0].getAttribute("aria-label")).toBe("Message 1 of 6: question 0");
    expect(list[2].classList.contains("chat-message-rail-tick-active")).toBe(true);
    expect(list[2].getAttribute("aria-current")).toBe("location");
    setActive("u4");
    expect(ticks(el)[4].classList.contains("chat-message-rail-tick-active")).toBe(true);
  });

  it("is one tab stop, moves with the arrow keys and jumps on Enter", () => {
    const { el, onJump } = mount(marks(6), "u2");
    const list = ticks(el);
    expect(list.filter((t) => t.tabIndex === 0)).toEqual([list[2]]);

    list[2].focus();
    list[2].dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }));
    expect(document.activeElement).toBe(list[3]);
    // Focus shows the same preview hover does.
    expect(el.querySelector(".chat-message-rail-preview")?.textContent).toContain("question 3");

    list[3].dispatchEvent(new KeyboardEvent("keydown", { key: "End", bubbles: true }));
    expect(document.activeElement).toBe(list[5]);

    // Enter on a button is a click with detail 0.
    list[5].dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 0 }));
    expect(onJump).toHaveBeenCalledWith("u5", 50);
  });

  it("previews and jumps to the tick nearest the pointer", () => {
    const { el, onJump } = mount(marks(6));
    const rail = el.querySelector<HTMLElement>(".chat-message-rail")!;
    // jsdom rects are all zero, so clientY is the offset into the rail; tick 5 sits at 400 * 50/59.
    rail.dispatchEvent(new MouseEvent("mousemove", { bubbles: true, clientY: 335 }));
    expect(el.querySelector(".chat-message-rail-preview")?.textContent).toContain("question 5");
    rail.dispatchEvent(new MouseEvent("click", { bubbles: true, clientY: 335, detail: 1 }));
    expect(onJump).toHaveBeenCalledWith("u5", 50);
    rail.dispatchEvent(new MouseEvent("mouseleave", { bubbles: true }));
    expect(el.querySelector(".chat-message-rail-preview")).toBeNull();
  });
});
