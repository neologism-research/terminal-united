#!/usr/bin/env node
/**
 * Generates a Homebrew Formula (`terminal-club.rb`) for prebuilt GitHub Release
 * binaries using SHA256SUMS.txt.
 *
 * Usage:
 *   node scripts/generate-homebrew-formula.mjs \
 *     --version v0.2.0 \
 *     --checksums ./artifacts/SHA256SUMS.txt \
 *     --out ./Formula/terminal-club.rb
 */

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const REPO = "neologism-research/terminal-united";

function parseArgs(argv) {
  const args = {};
  for (let i = 0; i < argv.length; i++) {
    const key = argv[i];
    if (key === "--version" || key === "--checksums" || key === "--out") {
      args[key.slice(2)] = argv[++i];
    } else {
      throw new Error(`Unknown argument: ${key}`);
    }
  }
  if (!args.version || !args.checksums) {
    throw new Error(
      "Usage: generate-homebrew-formula.mjs --version <vX.Y.Z> --checksums <SHA256SUMS.txt> [--out <path>]"
    );
  }
  return args;
}

export function parseChecksums(text) {
  const map = new Map();
  for (const rawLine of text.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line) continue;
    const match = line.match(/^([0-9a-fA-F]{64})\s+\*?(.+)$/);
    if (match) {
      map.set(path.basename(match[2].trim()), match[1].toLowerCase());
    }
  }
  return map;
}

export function renderFormula({ tag, checksums }) {
  const cleanVersion = tag.replace(/^v/, "");
  const normalizedTag = tag.startsWith("v") ? tag : `v${tag}`;
  const baseUrl = `https://github.com/${REPO}/releases/download/${normalizedTag}`;

  const required = {
    darwinArm64: "tu-aarch64-apple-darwin.tar.gz",
    darwinX64: "tu-x86_64-apple-darwin.tar.gz",
    linuxArm64: "tu-aarch64-unknown-linux-gnu.tar.gz",
    linuxX64: "tu-x86_64-unknown-linux-gnu.tar.gz",
  };

  const sha = {};
  for (const [key, filename] of Object.entries(required)) {
    const digest = checksums.get(filename);
    if (!digest) {
      throw new Error(`Missing SHA-256 entry for ${filename}`);
    }
    sha[key] = digest;
  }

  return `class TerminalClub < Formula
  desc "Social terminal hangout with walkable rooms, chat, minigames, BBS, and AI agent presence"
  homepage "https://terminal-united.neologism.cc"
  version "${cleanVersion}"
  license "MIT"

  on_macos do
    if Hardware::CPU.arm?
      url "${baseUrl}/${required.darwinArm64}"
      sha256 "${sha.darwinArm64}"
    else
      url "${baseUrl}/${required.darwinX64}"
      sha256 "${sha.darwinX64}"
    end
  end

  on_linux do
    if Hardware::CPU.arm?
      url "${baseUrl}/${required.linuxArm64}"
      sha256 "${sha.linuxArm64}"
    else
      url "${baseUrl}/${required.linuxX64}"
      sha256 "${sha.linuxX64}"
    end
  end

  def install
    bin.install "tu"
    bin.install_symlink bin/"tu" => "terminal-club"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/terminal-club --version")
  end
end
`;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = parseArgs(process.argv.slice(2));
  const checksumsText = fs.readFileSync(path.resolve(args.checksums), "utf8");
  const formula = renderFormula({
    tag: args.version,
    checksums: parseChecksums(checksumsText),
  });

  if (args.out) {
    const outPath = path.resolve(args.out);
    fs.mkdirSync(path.dirname(outPath), { recursive: true });
    fs.writeFileSync(outPath, formula);
    console.log(`Wrote Homebrew formula to ${outPath}`);
  } else {
    process.stdout.write(formula);
  }
}
