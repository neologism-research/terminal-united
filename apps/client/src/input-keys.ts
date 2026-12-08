import type { DirInput } from "@tu/shared";
import type { Key } from "ink";

const INPUT_TO_DIR: Record<string, DirInput | undefined> = {
  w: "up",
  s: "down",
  a: "left",
  d: "right",
};

export function directionFromInput(
  input: string,
  key: Partial<Key>,
): DirInput | undefined {
  if (key.upArrow) return "up";
  if (key.downArrow) return "down";
  if (key.leftArrow) return "left";
  if (key.rightArrow) return "right";
  return INPUT_TO_DIR[input.toLowerCase()];
}

export function appendTextInput(
  value: string,
  input: string,
  key: Partial<Key>,
  options: { maxLength?: number; numbersOnly?: boolean } = {},
): string {
  if (key.backspace || key.delete) return value.slice(0, -1);
  if (key.return || key.escape || key.tab || key.ctrl) return value;

  const cleaned = input.replace(/[\r\n\t]/g, "");
  if (!cleaned) return value;
  if (options.numbersOnly && !/^\d+$/.test(cleaned)) return value;

  const next = value + cleaned;
  return typeof options.maxLength === "number"
    ? next.slice(0, options.maxLength)
    : next;
}
