#!/usr/bin/env node
/**
 * Verifies the npm package builder and CLI launcher shim end-to-end
 * by staging a mock platform package for the current host and executing it.
 */

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { buildNpmPackages, TARGETS } from "./build-npm-packages.mjs";

const hostKey = `${process.platform}-${process.arch}`;
const hostTarget = TARGETS.find(
  (t) => t.os.includes(process.platform) && t.cpu.includes(process.arch)
);

if (!hostTarget) {
  console.log(`Skipping npm launcher test on unsupported host ${hostKey}`);
  process.exit(0);
}

const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "tu-npm-test-"));
try {
  const artifactsDir = path.join(tmpDir, "artifacts");
  const outDir = path.join(tmpDir, "out");
  fs.mkdirSync(artifactsDir, { recursive: true });

  // Create mock tarballs for all 4 targets so full-bundle packaging is verified.
  for (const target of TARGETS) {
    const stage = path.join(tmpDir, `stage-${target.rustTarget}`);
    fs.mkdirSync(stage, { recursive: true });
    const mockBin = path.join(stage, "tu");
    fs.writeFileSync(
      mockBin,
      `#!/bin/sh\necho "mock-tu ${target.rustTarget} $*"\n`,
      { mode: 0o755 }
    );
    execFileSync("tar", [
      "-czf",
      path.join(artifactsDir, `tu-${target.rustTarget}.tar.gz`),
      "-C",
      stage,
      "tu",
    ]);
  }

  const built = buildNpmPackages({
    version: "v0.2.0",
    artifactsDir,
    outDir,
  });

  assert.equal(built.version, "0.2.0");
  assert.equal(built.platformPackages.length, 4);

  // Wire up node_modules so require.resolve finds the host platform package
  const nodeModules = path.join(built.metaPackage.dir, "node_modules");
  fs.mkdirSync(nodeModules, { recursive: true });
  fs.symlinkSync(
    path.join(outDir, hostTarget.pkgName),
    path.join(nodeModules, hostTarget.pkgName),
    "dir"
  );

  const shim = path.join(built.metaPackage.dir, "bin", "terminal-club.js");
  const output = execFileSync(process.execPath, [shim, "--version", "extra"], {
    encoding: "utf8",
  }).trim();

  assert.equal(output, `mock-tu ${hostTarget.rustTarget} --version extra`);

  const metaPkg = JSON.parse(
    fs.readFileSync(path.join(built.metaPackage.dir, "package.json"), "utf8")
  );
  assert.equal(metaPkg.version, "0.2.0");
  assert.equal(metaPkg.optionalDependencies[hostTarget.pkgName], "0.2.0");

  console.log(`PASS: npm package builder & launcher verified for ${hostKey}`);
} finally {
  fs.rmSync(tmpDir, { recursive: true, force: true });
}
