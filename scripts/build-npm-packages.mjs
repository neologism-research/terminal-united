#!/usr/bin/env node
/**
 * Builds the `terminal-club` meta package and its per-platform binary packages
 * from release tarballs (`tu-<target>.tar.gz`) or raw binaries.
 *
 * Usage:
 *   node scripts/build-npm-packages.mjs \
 *     --version 0.2.0 \
 *     --artifacts ./artifacts \
 *     --out ./npm-dist
 */

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(__dirname, "..");

export const TARGETS = [
  {
    rustTarget: "aarch64-apple-darwin",
    pkgName: "terminal-club-darwin-arm64",
    os: ["darwin"],
    cpu: ["arm64"],
  },
  {
    rustTarget: "x86_64-apple-darwin",
    pkgName: "terminal-club-darwin-x64",
    os: ["darwin"],
    cpu: ["x64"],
  },
  {
    rustTarget: "x86_64-unknown-linux-gnu",
    pkgName: "terminal-club-linux-x64",
    os: ["linux"],
    cpu: ["x64"],
    libc: ["glibc"],
  },
  {
    rustTarget: "aarch64-unknown-linux-gnu",
    pkgName: "terminal-club-linux-arm64",
    os: ["linux"],
    cpu: ["arm64"],
    libc: ["glibc"],
  },
];

function parseArgs(argv) {
  const args = {};
  for (let i = 0; i < argv.length; i++) {
    const key = argv[i];
    if (key === "--version" || key === "--artifacts" || key === "--out") {
      args[key.slice(2)] = argv[++i];
    } else if (key === "--allow-partial") {
      args.allowPartial = true;
    } else {
      throw new Error(`Unknown argument: ${key}`);
    }
  }
  if (!args.version || !args.artifacts || !args.out) {
    throw new Error(
      "Usage: build-npm-packages.mjs --version <semver> --artifacts <dir> --out <dir> [--allow-partial]"
    );
  }
  return args;
}

export function buildNpmPackages({ version, artifactsDir, outDir, allowPartial = false }) {
  const cleanVersion = version.replace(/^v/, "");
  const templatePath = path.join(REPO_ROOT, "npm", "terminal-club", "package.json");
  const templatePkg = JSON.parse(fs.readFileSync(templatePath, "utf8"));

  fs.rmSync(outDir, { recursive: true, force: true });
  fs.mkdirSync(outDir, { recursive: true });

  const builtPlatformPackages = [];

  for (const target of TARGETS) {
    const tarball = path.join(artifactsDir, `tu-${target.rustTarget}.tar.gz`);
    const rawBin = path.join(artifactsDir, `tu-${target.rustTarget}`);
    const hasTarball = fs.existsSync(tarball);
    const hasRawBin = fs.existsSync(rawBin);

    if (!hasTarball && !hasRawBin) {
      if (allowPartial) {
        continue;
      }
      throw new Error(
        `Missing release artifact for ${target.rustTarget}: expected ${tarball} or ${rawBin}`
      );
    }

    const pkgDir = path.join(outDir, target.pkgName);
    const binDir = path.join(pkgDir, "bin");
    fs.mkdirSync(binDir, { recursive: true });

    const destBin = path.join(binDir, "tu");
    if (hasTarball) {
      execFileSync("tar", ["-xzf", tarball, "-C", binDir], { stdio: "inherit" });
    } else {
      fs.copyFileSync(rawBin, destBin);
    }

    if (!fs.existsSync(destBin)) {
      throw new Error(`Archive ${tarball} did not contain expected binary "tu"`);
    }
    fs.chmodSync(destBin, 0o755);

    const platformManifest = {
      name: target.pkgName,
      version: cleanVersion,
      description: `Native binary for terminal-club (${target.rustTarget})`,
      license: templatePkg.license,
      homepage: templatePkg.homepage,
      repository: templatePkg.repository,
      os: target.os,
      cpu: target.cpu,
      ...(target.libc ? { libc: target.libc } : {}),
      files: ["bin/"],
      preferUnplugged: true,
    };

    fs.writeFileSync(
      path.join(pkgDir, "package.json"),
      JSON.stringify(platformManifest, null, 2) + "\n"
    );

    builtPlatformPackages.push({ name: target.pkgName, dir: pkgDir });
  }

  // Build meta package
  const metaDir = path.join(outDir, "terminal-club");
  const metaBinDir = path.join(metaDir, "bin");
  fs.mkdirSync(metaBinDir, { recursive: true });

  const shimSrc = path.join(REPO_ROOT, "npm", "terminal-club", "bin", "terminal-club.js");
  const shimDest = path.join(metaBinDir, "terminal-club.js");
  fs.copyFileSync(shimSrc, shimDest);
  fs.chmodSync(shimDest, 0o755);

  fs.copyFileSync(path.join(REPO_ROOT, "README.md"), path.join(metaDir, "README.md"));

  const optionalDependencies = {};
  for (const target of TARGETS) {
    optionalDependencies[target.pkgName] = cleanVersion;
  }

  const metaManifest = {
    ...templatePkg,
    version: cleanVersion,
    optionalDependencies,
  };

  fs.writeFileSync(
    path.join(metaDir, "package.json"),
    JSON.stringify(metaManifest, null, 2) + "\n"
  );

  return {
    version: cleanVersion,
    platformPackages: builtPlatformPackages,
    metaPackage: { name: "terminal-club", dir: metaDir },
  };
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = parseArgs(process.argv.slice(2));
  const result = buildNpmPackages({
    version: args.version,
    artifactsDir: path.resolve(args.artifacts),
    outDir: path.resolve(args.out),
    allowPartial: Boolean(args.allowPartial),
  });
  console.log(
    `Built ${result.platformPackages.length} platform package(s) + ${result.metaPackage.name}@${result.version} in ${args.out}`
  );
}
