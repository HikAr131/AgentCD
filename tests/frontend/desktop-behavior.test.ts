import { afterEach, describe, expect, it, vi } from "vitest";
import { installDesktopBehavior } from "../../src/app/desktop-behavior";

let uninstall: (() => void) | null = null;
afterEach(() => {
  uninstall?.();
  uninstall = null;
});

function press(init: KeyboardEventInit) {
  const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  document.body.dispatchEvent(event);
  return event;
}

describe("desktop behaviour", () => {
  it("blocks reload, print and zoom keys", () => {
    uninstall = installDesktopBehavior({ openSettings: () => undefined, production: true });
    expect(press({ key: "F5" }).defaultPrevented).toBe(true);
    expect(press({ key: "r", ctrlKey: true }).defaultPrevented).toBe(true);
    expect(press({ key: "p", ctrlKey: true }).defaultPrevented).toBe(true);
    expect(press({ key: "=", ctrlKey: true }).defaultPrevented).toBe(true);
    expect(press({ key: "I", ctrlKey: true, shiftKey: true }).defaultPrevented).toBe(true);
    expect(press({ key: "c", ctrlKey: true }).defaultPrevented).toBe(false);
  });

  it("opens settings on Ctrl+,", () => {
    const openSettings = vi.fn();
    uninstall = installDesktopBehavior({ openSettings, production: true });
    press({ key: ",", code: "Comma", ctrlKey: true });
    expect(openSettings).toHaveBeenCalledTimes(1);
  });

  it("keeps the context menu only in text fields", () => {
    uninstall = installDesktopBehavior({ openSettings: () => undefined, production: true });
    const plain = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
    document.body.dispatchEvent(plain);
    expect(plain.defaultPrevented).toBe(true);
    const input = document.createElement("textarea");
    document.body.append(input);
    const editing = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
    input.dispatchEvent(editing);
    expect(editing.defaultPrevented).toBe(false);
    input.remove();
  });
});
