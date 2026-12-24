import { afterEach, describe, expect, it } from "vitest";
import { nav } from "./nav";

afterEach(() => {
  nav.setArchductorThread(null);
  nav.goToDashboard();
});

describe("nav: the Archductor page", () => {
  it("selects an Archductor and leaves for a workspace", () => {
    nav.selectArchductor(7);
    expect(nav.activePage()).toBe("archductor");
    expect(nav.selectedArchductor()).toBe(7);
    nav.selectWorkspace("berlin");
    expect(nav.activePage()).toBe("workspace");
  });

  it("goes back and forward between Archductors", () => {
    nav.selectArchductor(1);
    nav.selectArchductor(2);
    nav.back();
    expect(nav.activePage()).toBe("archductor");
    expect(nav.selectedArchductor()).toBe(1);
    nav.forward();
    expect(nav.selectedArchductor()).toBe(2);
  });

  it("treats only the page's own thread as in view and focused", () => {
    nav.selectWorkspace("berlin");
    nav.selectChatThread(5);
    nav.selectArchductor(1);
    nav.setArchductorThread(40);
    nav.setWindowFocused(true);
    expect(nav.chatThreadInView(40)).toBe(true);
    expect(nav.chatThreadFocused(40)).toBe(true);
    // The workspace chat behind the page is not on screen while it is open.
    expect(nav.chatThreadInView(5)).toBe(false);
    expect(nav.chatThreadFocused(5)).toBe(false);
    nav.setWindowFocused(false);
    expect(nav.chatThreadFocused(40)).toBe(false);
    nav.setWindowFocused(true);
  });
});
