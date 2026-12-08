import { render } from "ink";
import React from "react";
import { TerminalUnitedApp } from "./app.js";

const instance = render(React.createElement(TerminalUnitedApp), {
  exitOnCtrlC: true,
  incrementalRendering: true,
});

try {
  await instance.waitUntilExit();
} catch (error) {
  console.error(error instanceof Error ? error.message : String(error));
  process.exit(1);
}
