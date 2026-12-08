#!/usr/bin/env node
"use strict";

const { spawnSync } = require("node:child_process");
const os = require("node:os");

const PLATFORM_PACKAGES = {
  "darwin-arm64": "terminal-club-darwin-arm64",
  "darwin-x64": "terminal-club-darwin-x64",
  "linux-x64": "terminal-club-linux-x64",
  "linux-arm64": "terminal-club-linux-arm64",
};

function resolveBinary() {
  if (process.env.TU_BINARY_PATH) {
    return process.env.TU_BINARY_PATH;
  }

  const key = `${process.platform}-${process.arch}`;
  const pkg = PLATFORM_PACKAGES[key];
  if (!pkg) {
    const supported = Object.keys(PLATFORM_PACKAGES).join(", ");
    console.error(
      `terminal-club: unsupported platform "${key}". Supported platforms: ${supported}.`
    );
    console.error(
      "You can build from source with Cargo: https://github.com/neologism-research/terminal-united"
    );
    process.exit(1);
  }

  try {
    return require.resolve(`${pkg}/bin/tu`);
  } catch {
    console.error(
      `terminal-club: failed to locate native binary package "${pkg}".`
    );
    console.error(
      "Try reinstalling without --no-optional (e.g. `npm i -g terminal-club` or `npx terminal-club`),"
    );
    console.error(
      "or download a release archive from https://github.com/neologism-research/terminal-united/releases."
    );
    process.exit(1);
  }
}

const binPath = resolveBinary();
const result = spawnSync(binPath, process.argv.slice(2), {
  stdio: "inherit",
});

if (result.error) {
  console.error(`terminal-club: failed to launch ${binPath}: ${result.error.message}`);
  process.exit(1);
}

if (result.signal) {
  const sigNum = os.constants.signals[result.signal];
  process.exit(typeof sigNum === "number" ? 128 + sigNum : 1);
}

process.exit(result.status ?? 0);
