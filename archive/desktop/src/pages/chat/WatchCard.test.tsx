// @vitest-environment jsdom
import { afterEach, describe, expect, it } from "vitest";
import { render } from "solid-js/web";
import { parseWatchDigest } from "@/lib/archductorWatch";
import { WatchCard } from "./WatchCard";

let dispose: (() => void) | undefined;
afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.innerHTML = "";
});

function mount(body: string) {
  const host = document.createElement("div");
  document.body.append(host);
  dispose = render(() => <WatchCard digest={parseWatchDigest(body)!} id="row-1" />, host);
  return host;
}

describe("WatchCard", () => {
  it("shows one coloured line per change under a 'Watch update · N changes' head", () => {
    const host = mount(
      [
        "[Archductor watch] Your monitored chats changed:",
        '- remote-listener · chat "Fix listener drop" (#11) is waiting for input',
        '- changes-count · chat "Count parity" (#12) finished its turn',
        "Read what happened.",
      ].join("\n"),
    );
    expect(host.querySelector(".arch-watch-head")?.textContent).toBe("Watch update· 2 changes");
    const lines = [...host.querySelectorAll(".arch-watch-card li")];
    expect(lines).toHaveLength(2);
    expect(lines[0].querySelector(".arch-dot.warn")).not.toBeNull();
    expect(lines[0].textContent).toBe("remote-listener· Fix listener dropis waiting for input");
    expect(lines[1].querySelector(".arch-dot.done")).not.toBeNull();
  });

  it("shows a target change and 'no longer monitoring' as cards too", () => {
    let host = mount("[Archductor watch] Your targets changed. You now monitor:\n- workspace berlin (all chats)\nTake a look.");
    expect(host.querySelector(".arch-watch-head b")?.textContent).toBe("Targets changed");
    expect(host.querySelector(".arch-watch-card li")?.textContent).toBe("workspace berlin (all chats)");
    dispose?.();
    document.body.innerHTML = "";
    host = mount("[Archductor watch] You are no longer monitoring anything.");
    expect(host.querySelector(".arch-watch-text")?.textContent).toBe("No longer monitoring anything.");
  });
});
