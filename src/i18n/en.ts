import type { Messages } from "./zh-CN";

export const en: Messages = {
  meta: { htmlLang: "en", clock: "12h" },
  app: { name: "AgentCD" },
  common: {
    cancel: "Cancel",
    close: "Close",
    copy: "Copy",
    copied: "Copied",
    back: "Back",
    reportProblem: "Report a Problem…",
    revealInFolder: "Show in Folder",
    revealing: "Showing…",
    opening: "Opening…",
    percent: "{n}%",
    listJoiner: " · ",
  },
  sources: {
    codex: "Codex",
    claude: "Claude",
    antigravity: "Antigravity",
  },
  window: {
    fiveHour: "5-hour",
    sevenDay: "Weekly",
    named: "{name} · {kind}",
    minutes: "{n} min",
    hours: "{n} h",
    days: "{n} days",
    other: "Other",
  },
  time: {
    soon: "Resets in under a minute",
    inMinutes: "Resets in {m} min",
    inHours: "Resets in {h} h",
    inHoursMinutes: "Resets in {h} h {m} min",
    atWeekday: "Resets {day} {time}",
    atDate: "Resets {date} {time}",
    shortMinutes: "{n}m",
    shortHours: "{n}h",
    date: "{monthName} {day}",
    months: ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
    weekdays: ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
    dataAgeHours: "Data from {n} h ago",
    dataAgeDays: "Data from {n} days ago",
    updatedNow: "Updated just now",
    updatedMinutes: "Updated {n} min ago",
    updatedHours: "Updated {n} h ago",
    updatedDays: "Updated {n} days ago",
  },
  status: {
    loading: "Reading…",
    notInstalled: {
      codex: "Codex wasn’t found. It will appear here once it’s installed.",
      claude: "Neither Claude for desktop nor Claude Code was found. It will appear here once installed.",
      antigravity: "Antigravity wasn’t found. It will appear here once it’s installed.",
    },
    noData: {
      codex: "No usage recorded yet. Send a message in Codex and it will appear.",
      claude: "No usage recorded yet. Send a message in Claude for desktop and it will appear.",
      antigravity: "No usage recorded yet. Send a message in Antigravity and it will appear.",
    },
    errorApp: "Couldn’t read {name} usage. This is a problem in AgentCD and will be fixed in a later version.",
    errorEnvironment: {
      codex:
        "Couldn’t read the records Codex keeps on this computer. This is a system problem, not an AgentCD problem. Make sure Codex opens normally.",
      claude:
        "Couldn’t read the usage cache of Claude for desktop. This is a system problem, not an AgentCD problem. Make sure Claude for desktop opens normally.",
      antigravity:
        "The agy usage command didn’t finish. This is a system problem, not an AgentCD problem. Run agy once in a terminal to make sure it starts.",
    },
    errorUnknown:
      "Couldn’t read {name} usage, and the cause isn’t clear yet. Choose “Report a Problem…” to send the diagnostic package to the author.",
    errorCodes: {
      antigravity: {
        unsupported:
          "This version of agy is too old or its version can’t be read. This is an agy problem, not an AgentCD problem. Update agy to the latest version.",
        timeout:
          "The agy usage command timed out. This is a system problem, not an AgentCD problem. Run agy once in a terminal to make sure it starts.",
      },
    },
  },
  failure: {
    app: "{what} This is a problem in AgentCD.",
    environment: "{what} This is a system problem, not an AgentCD problem.",
    unknown:
      "{what} The cause isn’t clear yet. Export a diagnostic package in About and send it to the author through Report a Problem.",
    codes: {
      autostartFailed:
        "{what} This is a system problem, not an AgentCD problem. Make sure AgentCD isn’t disabled in your system’s startup items (login items) and that security software isn’t blocking it.",
      saveFailed:
        "{what} This is a system problem, not an AgentCD problem. Make sure the disk has free space and security software isn’t blocking the write.",
      openFailed:
        "{what} This is a system problem, not an AgentCD problem. Make sure a default browser is set and the file manager opens normally.",
    },
    settings: "The setting wasn’t saved.",
    external: "The browser didn’t open.",
    logs: "The log folder didn’t open.",
    diagnostics: "The diagnostics package wasn’t saved.",
    reveal: "The file couldn’t be shown.",
    reset: "Local data wasn’t removed.",
    window: "The window didn’t open.",
    quit: "AgentCD didn’t quit.",
    connection: "Usage can’t be read right now.",
  },
  panel: {
    refresh: "Refresh",
    refreshing: "Refreshing",
    orb: "Floating Gauge",
    settings: "Settings…",
    quit: "Quit",
    allDisabled: "All usage sources are turned off. Turn on at least one in Settings to see usage here.",
    openSources: "Open Usage Sources",
    windowSummary: "{label}: {percent} left",
    depleted: "Used up",
  },
  orb: {
    label: "AgentCD floating gauge. Click to open the panel; drag to move it.",
    empty: "No usage",
    loading: "Reading",
    depleted: "Used up",
  },
  settings: {
    nav: {
      general: "General",
      sources: "Usage Sources",
      about: "About",
      feedback: "Report a Problem",
      label: "Settings",
    },
    windowControls: { minimize: "Minimize", close: "Close" },
    general: {
      appearance: "Appearance",
      appearanceOptions: { system: "Automatic", light: "Light", dark: "Dark" },
      language: "Language",
      languageOptions: { system: "Automatic", "zh-CN": "简体中文", en: "English" },
      resetStyle: "Reset Time",
      resetStyleOptions: { weekday: "Weekday", date: "Date" },
      launchAtLogin: "Open at Login",
      showOrb: "Show Floating Gauge",
      showTaskbar: "Show Usage in the Taskbar",
      notifications: "Notifications",
      notifyReset: "Notify When Usage Resets",
      notifyResetNote: "When a limit that was more than half used resets",
      notifyLow: "Remind When Usage Is Low",
      lowThreshold: "Remaining Below",
    },
    sources: {
      readFrom: {
        codex: "Reads the records Codex keeps on this computer",
        claude: "Reads the usage cache of Claude for desktop or Claude Code",
        claudeDesktopCache: "Reads the usage cache of Claude for desktop",
        claudeCodeCache: "Reads the usage cache of Claude Code",
        antigravity: "Runs agy’s own usage command, which uses no quota",
        agyReport: "Runs agy’s own usage command, which uses no quota",
        agyServer: "Reads usage from the running Antigravity, which uses no quota",
      },
      state: {
        loading: "Reading…",
        notInstalled: "Not found",
        noData: "No records yet",
        error: "Couldn’t read",
      },
      switchLabel: "Read {name} usage",
      privacy:
        "AgentCD only reads what these apps leave on this computer. It never reads account passwords or sign-in tokens, and it sends nothing anywhere.",
    },
    about: {
      version: "Version {version}",
      project: {
        label: "AgentCD on GitHub",
        repo: "HikAr131/AgentCD",
        repoNote: "If you find it useful, a Star on GitHub is always appreciated.",
        repoAria: "Open the AgentCD project on GitHub in the browser",
        issues: "Suggestions and Feedback",
        issuesNote: "Hit a problem or have an idea? Tell me on GitHub Issues.",
        issuesAria: "Open AgentCD’s GitHub Issues in the browser",
      },
      maintenanceLabel: "Updates and Diagnostics",
      logsTitle: "Logs and Diagnostics",
      logsNote: "Kept on this computer. You decide who gets them.",
      openLogs: "Open Log Folder",
      exportDiagnostics: "Export Diagnostics",
      exporting: "Exporting…",
      diagnosticsSaved: "Diagnostics saved: {file}",
      resetData: "Remove Local Data and Quit",
      resetTitle: "Remove local data and quit?",
      resetMessage:
        "Everything in {path} will be deleted, including settings and logs. AgentCD quits afterwards, and the deleted data can’t be recovered.",
      resetConfirm: "Remove and Quit",
      resetting: "Removing…",
      previewNoop: "The preview doesn’t perform this action.",
      author: {
        note: "Have a suggestion or feedback? Let me know on any of these platforms or in GitHub Issues.",
        listLabel: "The developer’s pages",
        openPlatform: "Open the {platform} page in the browser: {account}",
        platforms: {
          douyin: { name: "抖音", account: "Hikari（三角洲行动）" },
          bilibili: { name: "B站", account: "Hikari三角洲行动" },
          xiaohongshu: { name: "小红书", account: "Hikari（三角洲行动）" },
        },
      },
      disclaimer: "Disclaimer",
    },
  },
  disclaimer: {
    title: "Disclaimer",
    sections: [
      {
        title: "About This Software",
        paragraphs: [
          "AgentCD is free, open-source software under the MIT License and offers no paid services. Its source code and the full license text are in its GitHub repository. The software is provided as is, with no promise that it suits any particular purpose or that it will keep being updated or fixed.",
        ],
      },
      {
        title: "What It Does and the Risks",
        paragraphs: [
          "AgentCD only reads the records and caches that Codex, Claude and Antigravity leave on this computer, to show how much usage is left and when it resets. It never reads account passwords, sign-in tokens or cookies, never contacts these vendors’ servers, and sends nothing anywhere.",
          "These records and caches use formats the vendors have not published, and they can change at any time. When a format changes, AgentCD shows that it can’t read it instead of guessing a number, so that usage may be unavailable until AgentCD catches up.",
          "The numbers come from the last record each app wrote and can be older than reality; Claude for desktop only refreshes its cache while you use it. The vendors’ own pages are always authoritative.",
          "To read Antigravity usage, AgentCD runs agy’s own /usage command in the background from time to time. The command only reports usage and uses no quota; each run takes a few seconds and briefly uses some memory.",
          "Computers differ widely in system version, security software and app versions, so AgentCD can’t be guaranteed to work on every device.",
        ],
      },
      {
        title: "Your Responsibility",
        paragraphs: [
          "How you use each service is up to you. You are responsible for interruptions or extra costs caused by relying on the numbers AgentCD shows (for example, when usage has changed but the record hasn’t), and for the results of security software blocking it or of editing or deleting the apps’ local files.",
        ],
      },
    ],
    componentsTitle: "Third-Party Components",
    componentsIntro:
      "The open-source components used here belong to their authors and are used under their licences. Each is listed with its version and licence; open one to read the full text.",
    groups: { cargo: "Rust Crates", npm: "npm Packages" },
    agentSpeedNote: "Usage-reading rules adapted from",
    contactTitle: "Contact",
    contact: "Send questions and suggestions through any channel on the About page, or use Report a Problem in the sidebar.",
  },
  feedback: {
    title: "Report a Problem",
    intro:
      "The diagnostics package holds AgentCD’s logs and the reading status of each source, with no accounts, passwords or sign-in tokens. After saving it, attach it on the feedback page.",
    descriptionLabel: "Describe the problem",
    descriptionHint:
      "The package records what AgentCD did, but only you know what you saw. One sentence helps most: which page, what you did, what happened.",
    placeholder:
      "For example: Codex keeps saying no usage is recorded; Claude’s reset time differs from the website; the floating gauge won’t move… The more specific, the better.",
    required: "Write a sentence to continue. Without it, the package rarely shows what went wrong.",
    counter: "{n} / {max}",
    save: "Save Diagnostics",
    saving: "Saving…",
    openIssues: "Open Feedback Page",
    saved: "Saved {file}. Attach it on the feedback page.",
    emailToggle: "Can’t use GitHub? Send it by email instead",
    emailStep1: "Click “Save Diagnostics” above. The file name and “Show in Folder” will appear here.",
    emailStep2Before: "Open your usual email and write a new message to",
    emailStep2After: " with the subject “AgentCD feedback”.",
    emailStep3:
      "Attach the diagnostics package and send. If you can’t find it, click “Show in Folder” and drag the file into the message. The body can stay empty; your description is already in the package.",
    addressLabel: "Recipient email address",
    prefill: "{name}: {message} ({code})",
  },
  update: {
    title: "Version {version} Is Available",
    lead: "You’re using version {current}. You can also update anytime from About.",
    notesTitle: "What’s New",
    moreNotes: "Full Release Notes",
    moreNotesAria: "Open the release page in the browser to read the full release notes",
    footInstall:
      "AgentCD downloads and verifies the new version, then restarts. If anything goes wrong, it switches back to this version.",
    footDownload: "The download page opens in your browser.",
    later: "Later",
    install: "Update Now",
    download: "Download",
    downloading: "Downloading…",
    restarting: "Restarting…",
    cancelDownload: "Cancel Download",
    cancelling: "Cancelling…",
    cancelled: "Download cancelled. You can update anytime.",
    current: "AgentCD {version}",
    aboutTitle: "Software Update",
    check: "Check for Updates",
    checking: "Checking…",
    upToDate: "AgentCD is up to date",
    available: "Version {version} is available",
    navBadge: "Update available",
    errors: {
      network:
        "Can’t reach GitHub. This is a network problem, not an AgentCD problem. Make sure this computer can open github.com and, if you use a proxy, that it’s turned on.",
      download:
        "The new version didn’t finish downloading. This is a network problem, not an AgentCD problem. Make sure the connection is stable and, if you use a proxy, that it’s turned on, then try again.",
      replace:
        "AgentCD couldn’t switch to the new version; this version still works. This is a system problem, not an AgentCD problem. Make sure the folder AgentCD is in isn’t read-only and that security software or another app isn’t using the file.",
      manifest: "The update information couldn’t be read, so the update stopped and no files were changed. Try again later.",
      signature: "The update information didn’t pass the signature check, so the update stopped and no files were changed.",
      verify: "The downloaded version didn’t pass verification, so the update stopped and no files were changed. Try again.",
      busy: "Another update is already in progress. Try again in a moment.",
      unknown:
        "The update ran into a problem, and the cause isn’t clear yet. Choose “Report a Problem…” to send the diagnostic package to the author.",
    },
  },
};
