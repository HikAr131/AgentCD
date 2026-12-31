import { call, nativeHost } from "../../bridge/host";
import claude from "./logos/claude.svg";
import gemini from "./logos/gemini.svg";
import gpt from "./logos/gpt.svg";
import type { Vendor } from "./report";

export interface Artwork {
  image: HTMLCanvasElement | HTMLImageElement;
  figure: boolean;
}

const logos = { claude, gpt, gemini };

// Remove transparent margins before fitting the full figure into the right column.
export function trim(bytes: ArrayBuffer): HTMLCanvasElement | undefined {
  const width = 512, height = 640;
  if (bytes.byteLength !== width * height * 4) return;
  const pixels = new Uint8ClampedArray(bytes);
  let x0 = width, y0 = height, x1 = -1, y1 = -1;
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      if (pixels[(y * width + x) * 4 + 3] <= 8) continue;
      x0 = Math.min(x0, x);
      x1 = Math.max(x1, x);
      y0 = Math.min(y0, y);
      y1 = Math.max(y1, y);
    }
  }
  if (x1 < x0 || y1 < y0) return;
  const image = document.createElement("canvas");
  image.width = x1 - x0 + 1;
  image.height = y1 - y0 + 1;
  const context = image.getContext("2d");
  if (!context) return;
  context.putImageData(new ImageData(pixels, width, height), -x0, -y0);
  return image;
}

export async function artwork(vendor: Vendor): Promise<Artwork> {
  if (nativeHost) {
    try {
      const image = trim(await call<ArrayBuffer>("share_character", { vendor }));
      if (image) return { image, figure: true };
    } catch {
      // Missing or unusable local art never prevents offline export.
    }
  }
  const image = new Image();
  image.src = logos[vendor];
  await image.decode();
  return { image, figure: false };
}
