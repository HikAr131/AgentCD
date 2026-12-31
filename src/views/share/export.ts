import { call, nativeHost } from "../../bridge/host";
import type { Action } from "./report";

export async function exportCard(action: Action, canvas: HTMLCanvasElement, name: string) {
  if (nativeHost) {
    const data = canvas.toDataURL("image/png").split(",")[1];
    return call<boolean>("share_export", { action, name, data });
  }
  const blob = await new Promise<Blob>((resolve, reject) =>
    canvas.toBlob(value => value ? resolve(value) : reject(new Error("png")), "image/png"));
  if (action === "copy") {
    await navigator.clipboard.write([new ClipboardItem({ "image/png": blob })]);
  } else if (action === "share") {
    const file = new File([blob], name + ".png", { type: blob.type });
    await navigator.share({ files: [file] });
  } else {
    const link = document.createElement("a");
    link.href = URL.createObjectURL(blob);
    link.download = name + ".png";
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 1000);
  }
  return true;
}
