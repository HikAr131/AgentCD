import { shallowRef } from "vue";

export type ToastTone = "neutral" | "danger";

export interface ToastAction {
  label: string;
  run: () => void;
}

export interface Toast {
  id: number;
  message: string;
  tone: ToastTone;
  action?: ToastAction;
  duration: number;
}

// One toast at a time; a newer one replaces the current one.
export const currentToast = shallowRef<Toast | null>(null);
let nextId = 1;

export function showToast(
  message: string,
  options: { tone?: ToastTone; action?: ToastAction; duration?: number } = {},
): number {
  const toast: Toast = {
    id: nextId++,
    message,
    tone: options.tone ?? "neutral",
    action: options.action,
    duration: options.duration ?? (options.action ? 6000 : 4000),
  };
  currentToast.value = toast;
  return toast.id;
}

export function dismissToast(id?: number) {
  if (id === undefined || currentToast.value?.id === id) currentToast.value = null;
}
