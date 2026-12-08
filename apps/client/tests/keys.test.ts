import { describe, expect, it } from "vitest";
import { directionFromInput } from "../src/input-keys.js";

describe("client key mapping", () => {
  it("maps WASD + arrows", () => {
    expect(directionFromInput("w", {})).toBe("up");
    expect(directionFromInput("", { upArrow: true })).toBe("up");
    expect(directionFromInput("d", {})).toBe("right");
    expect(directionFromInput("x", {})).toBeUndefined();
  });
});
