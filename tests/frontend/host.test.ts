import { describe, expect, it } from "vitest";
import { describeFailure } from "../../src/bridge/host";

describe("describeFailure", () => {
  it("sorts the shell's string codes into the three classes", () => {
    expect(describeFailure("openFailed")).toEqual({ kind: "environment", code: "openFailed" });
    expect(describeFailure("autostartFailed").kind).toBe("environment");
    expect(describeFailure("unknownLink").kind).toBe("app");
    expect(describeFailure("invalid:lowThreshold").kind).toBe("app");
    expect(describeFailure("helperFailed").kind).toBe("unknown");
  });

  it("keeps structured errors and falls back to unknown", () => {
    expect(describeFailure({ kind: "app", code: "x" })).toEqual({ kind: "app", code: "x" });
    expect(describeFailure({ code: "y" })).toEqual({ kind: "unknown", code: "y" });
    expect(describeFailure(undefined)).toEqual({ kind: "unknown", code: "unspecified" });
  });
});
