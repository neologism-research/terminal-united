import { describe, expect, it } from "vitest";
import {
  isValidPassword,
  isValidUsername,
  usernameToEmail,
} from "../src/auth-validation.js";

describe("auth validation", () => {
  it("validates input shape", () => {
    expect(isValidUsername("ab")).toBe(false);
    expect(isValidUsername("good_one")).toBe(true);
    expect(isValidPassword("123")).toBe(false);
    expect(isValidPassword("longenough")).toBe(true);
  });

  it("maps terminal usernames to deterministic auth emails", () => {
    expect(usernameToEmail("Alice_1")).toBe("alice_1@terminal-united.local");
  });
});
