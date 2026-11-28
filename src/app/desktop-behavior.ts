// Keep the web view from behaving like a browser (通用方案 3.8): no page context menu outside
// text fields, no reload / print / zoom keys, no Ctrl+wheel zoom, no file drops that navigate,
// no developer tools in release builds. Ctrl+, (⌘, on macOS) opens Settings.

interface DesktopBehaviorOptions {
  openSettings: () => void;
  production: boolean;
}

export function installDesktopBehavior({ openSettings, production }: DesktopBehaviorOptions) {
  const controller = new AbortController();
  const { signal } = controller;
  document.addEventListener(
    "keydown",
    (event) => {
      const key = event.key.toLowerCase();
      const command = (event.ctrlKey || event.metaKey) && !event.altKey;
      if (command && (key === "," || event.code === "Comma")) {
        event.preventDefault();
        event.stopImmediatePropagation();
        if (!event.repeat) openSettings();
        return;
      }
      const browserCommand =
        key === "f5" ||
        (command && ["r", "p", "+", "=", "-", "0", "f", "g", "u", "s", "o", "j"].includes(key));
      const developerCommand =
        production &&
        (key === "f12" || key === "f7" || (command && event.shiftKey && ["i", "j", "c"].includes(key)));
      if (browserCommand || developerCommand) {
        event.preventDefault();
        event.stopImmediatePropagation();
      }
    },
    { capture: true, signal },
  );
  document.addEventListener(
    "contextmenu",
    (event) => {
      const editing =
        event.target instanceof Element &&
        event.target.closest('input, textarea, [contenteditable="true"]');
      if (!editing) event.preventDefault();
    },
    { signal },
  );
  document.addEventListener(
    "wheel",
    (event) => {
      if (event.ctrlKey || event.metaKey) event.preventDefault();
    },
    { passive: false, signal },
  );
  for (const type of ["dragover", "drop"])
    document.addEventListener(type, (event) => event.preventDefault(), { signal });
  return () => controller.abort();
}
