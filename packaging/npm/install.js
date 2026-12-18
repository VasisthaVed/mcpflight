#!/usr/bin/env node
// Downloads the mcpflight binary for this platform from GitHub Releases.
// One thin wrapper around the same release artifacts as every other channel.
"use strict";

const { execFileSync } = require("node:child_process");
const fs = require("node:fs");
const https = require("node:https");
const path = require("node:path");

const VERSION = require("./package.json").version;
const TARGETS = {
  "darwin-arm64": "aarch64-apple-darwin",
  "linux-x64": "x86_64-unknown-linux-gnu",
  "win32-x64": "x86_64-pc-windows-msvc",
};
const target = TARGETS[`${process.platform}-${process.arch}`];
if (!target) {
  console.error(
    `mcpflight: no prebuilt binary for ${process.platform}-${process.arch} - try: cargo install mcpflight`,
  );
  process.exit(1);
}

const archive = `mcpflight-v${VERSION}-${target}.tar.gz`;
const url = `https://github.com/VasisthaVed/mcpflight/releases/download/v${VERSION}/${archive}`;
const dir = path.join(__dirname, "vendor");
fs.mkdirSync(dir, { recursive: true });
const file = path.join(dir, archive);

function download(link, dest, redirects = 5) {
  return new Promise((resolve, reject) => {
    https
      .get(link, { headers: { "User-Agent": "mcpflight-npm" } }, (res) => {
        if (res.statusCode >= 300 && res.statusCode < 400 && res.headers.location && redirects > 0) {
          res.resume();
          download(res.headers.location, dest, redirects - 1).then(resolve, reject);
          return;
        }
        if (res.statusCode !== 200) {
          reject(new Error(`HTTP ${res.statusCode} for ${link}`));
          res.resume();
          return;
        }
        const out = fs.createWriteStream(dest);
        res.pipe(out);
        out.on("finish", () => out.close(resolve));
        out.on("error", reject);
      })
      .on("error", reject);
  });
}

download(url, file)
  .then(() => {
    execFileSync("tar", ["-xzf", file, "-C", dir], { stdio: "inherit" });
    fs.rmSync(file);
    console.log(`mcpflight: installed ${VERSION} (${target})`);
  })
  .catch((error) => {
    console.error(`mcpflight: install failed - ${error.message}`);
    console.error("try: cargo install mcpflight");
    process.exit(1);
  });
