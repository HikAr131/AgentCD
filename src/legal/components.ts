import agentSpeed from "./licenses/agent-speed-LICENSE.txt?raw";
import ccBy from "./licenses/cc-by-4.0.txt?raw";
import fontisto from "./licenses/fontisto-LICENSE.txt?raw";
import lucide from "./licenses/lucide-LICENSE.txt?raw";
import platformIcons from "./licenses/platform-icons-NOTICE.txt?raw";
import remixIcon from "./licenses/remix-icon-LICENSE.txt?raw";
import simpleIconsDisclaimer from "./licenses/simple-icons-DISCLAIMER.md?raw";
import simpleIcons from "./licenses/simple-icons-LICENSE.md?raw";
import streamline from "./licenses/streamline-logos-README.md?raw";
import resourceHan from "./licenses/resource-han-rounded-OFL.txt?raw";
import tauriApache from "./licenses/tauri-LICENSE-APACHE-2.0.txt?raw";
import tauriMit from "./licenses/tauri-LICENSE-MIT.txt?raw";
import vue from "./licenses/vue-LICENSE.txt?raw";

// Third-party components shipped in AgentCD, shown in the disclaimer's last section.
// Hand-kept for now; a build script will collect every npm and cargo dependency (PLAN P4).

export interface LicenseText {
  name: string;
  text: string;
}

export interface ThirdPartyComponent {
  id: string;
  name: string;
  version: string;
  license: string;
  copyright: string;
  texts: LicenseText[];
}

export const THIRD_PARTY: readonly ThirdPartyComponent[] = [
  {
    id: "tauri",
    name: "Tauri",
    version: "2.12.7",
    license: "MIT / Apache-2.0",
    copyright: "Copyright (c) 2017 - Present Tauri Apps Contributors",
    texts: [
      { name: "MIT", text: tauriMit },
      { name: "Apache-2.0", text: tauriApache },
    ],
  },
  {
    id: "vue",
    name: "Vue",
    version: "3.5.44",
    license: "MIT",
    copyright: "Copyright (c) 2018-present, Yuxi (Evan) You",
    texts: [{ name: "MIT", text: vue }],
  },
  {
    id: "lucide",
    name: "Lucide",
    version: "1.55.0",
    license: "ISC",
    copyright: "Copyright (c) Lucide Icons and Contributors",
    texts: [{ name: "ISC", text: lucide }],
  },
  {
    id: "resource-han-rounded",
    name: "Resource Han Rounded",
    version: "0.990",
    license: "OFL-1.1",
    copyright: "Copyright © 2018—2022 Cyano Hao. Portions © 2014-2021 Adobe",
    texts: [{ name: "SIL Open Font License 1.1", text: resourceHan }],
  },
  {
    id: "agent-speed",
    name: "agent-speed",
    version: "spec/QUOTAS.md",
    license: "MIT",
    copyright: "Copyright (c) 2026 zoefix",
    texts: [{ name: "MIT", text: agentSpeed }],
  },
  {
    id: "platform-icons",
    name: "Douyin · Bilibili · Xiaohongshu icons",
    version: "2026-10-17",
    license: "CC BY 4.0 / Remix Icon License / CC0 1.0",
    copyright: "Streamline · Remix Design · Simple Icons",
    texts: [
      { name: "NOTICE", text: platformIcons },
      { name: "Streamline Logos README", text: streamline },
      { name: "CC BY 4.0", text: ccBy },
      { name: "Remix Icon License", text: remixIcon },
      { name: "Simple Icons LICENSE", text: simpleIcons },
      { name: "Simple Icons DISCLAIMER", text: simpleIconsDisclaimer },
    ],
  },
  {
    id: "fontisto-github",
    name: "GitHub icon (Fontisto, via SVG Repo #394174)",
    version: "2026-11-27",
    license: "MIT",
    copyright: "Copyright (c) 2017 Fontisto (@kenangundogan)",
    texts: [{ name: "MIT", text: fontisto }],
  },
];
