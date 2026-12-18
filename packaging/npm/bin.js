#!/usr/bin/env node
// Runs the mcpflight binary that install.js downloaded for this platform.
"use strict";

const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const path = require("node:path");

const exe = process.platform === "win32" ? "mcpflight.exe" : "mcpflight";
const bin = path.join(__dirname, "vendor", exe);
if (!fs.existsSync(bin)) {
  console.error("mcpflight: binary missing - reinstall with `npm rebuild mcpflight`");
  process.exit(1);
}
const result = spawnSync(bin, process.argv.slice(2), { stdio: "inherit" });
if (result.error) {
  console.error(`mcpflight: ${result.error.message}`);
  process.exit(1);
}
process.exit(result.status === null ? 1 : result.status);
