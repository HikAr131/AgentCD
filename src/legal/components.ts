import index from "./generated/components.json";

// Third-party components shipped in AgentCD, shown in the disclaimer's last section. Generated
// by scripts/build-notices.mjs from src/legal/manual.json, the Cargo graph and the npm
// production closure. Only the hand-kept entries and group sizes are bundled with the page;
// the package lists and the full texts are separate chunks loaded on demand.

export interface LicenseRef {
  name: string;
  ref: string;
}

export interface ThirdPartyComponent {
  id: string;
  name: string;
  version: string;
  license: string;
  copyright?: string;
  repository?: string;
  note?: string;
  texts: LicenseRef[];
}

export type PackageGroupId = "cargo" | "npm";

export interface PackageGroup {
  /** Also the key of the group's display name in `messages.disclaimer.groups`. */
  id: PackageGroupId;
  count: number;
}

export const FEATURED: readonly ThirdPartyComponent[] = index.featured;

export const PACKAGE_GROUPS: readonly PackageGroup[] = index.groups.map((group) => ({
  id: group.id as PackageGroupId,
  count: group.count,
}));

type Packages = Record<PackageGroupId, ThirdPartyComponent[]>;
type Texts = Record<string, string>;

// One lazy chunk per first hex digit of the text hash (see scripts/build-notices.mjs).
const shardLoaders = import.meta.glob<Texts>("./generated/texts/*.json", { import: "default" });

let packages: Promise<Packages> | undefined;
const shards = new Map<string, Promise<Texts>>();

function retrying<T>(load: () => Promise<T>, forget: () => void): Promise<T> {
  return load().catch((error: unknown) => {
    forget();
    throw error;
  });
}

/** The crates and npm packages of each group; a failed load is retried on the next call. */
export function loadPackages(): Promise<Packages> {
  packages ??= retrying(
    () => import("./generated/packages.json").then((module) => module.default as Packages),
    () => (packages = undefined),
  );
  return packages;
}

/** The full texts behind `refs` (`LicenseRef.ref`), loading only the shards they live in. */
export async function loadLicenseTexts(refs: readonly string[]): Promise<Texts> {
  const digits = [...new Set(refs.map((ref) => ref[0]))];
  const loaded = await Promise.all(
    digits.map((digit) => {
      const path = `./generated/texts/license-texts-${digit}.json`;
      const loader = shardLoaders[path];
      if (!loader) return Promise.reject(new Error(`No license text shard ${digit}`));
      let shard = shards.get(digit);
      if (!shard) {
        shard = retrying(loader, () => shards.delete(digit));
        shards.set(digit, shard);
      }
      return shard;
    }),
  );
  const all: Texts = Object.assign({}, ...loaded);
  return Object.fromEntries(refs.filter((ref) => ref in all).map((ref) => [ref, all[ref]]));
}
