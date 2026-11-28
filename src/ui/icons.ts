import shared from "./shared-icons.json";

// The author's shared small-tool icon set (Lucide 1.55.0, ISC), copied into shared-icons.json: 24 grid,
// 1.5 stroke, round caps, currentColor. Only these shapes are used; nothing is drawn here.

export interface IconShape {
  nodes: readonly (readonly [string, Readonly<Record<string, string>>])[];
}

type SharedName = keyof typeof shared.icons;
export type IconName = SharedName;

export const icons = shared.icons as unknown as Record<IconName, IconShape>;
export const iconGrid = shared.grid;
export const iconStrokeWidth = shared.strokeWidth;
