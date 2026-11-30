#!/usr/bin/env node
// 1panel-agent-cli 的 npm 入口:找到本平台的二进制包并原样转交。
// 平台包由 optionalDependencies 安装,npm/pnpm/yarn 按 os/cpu 只装匹配的那一个。
"use strict";

const { spawn } = require("child_process");
const path = require("path");
const platforms = require("./platforms.json");

const SCOPE = "@lyzz0612/1panel-agent-cli";

function resolveBinary() {
  const key = `${process.platform}-${process.arch}`;
  const entry = platforms.find((p) => p.key === key);
  if (!entry) {
    const supported = platforms.map((p) => p.key).join(", ");
    fail(
      `不支持的平台 ${key}。支持: ${supported}\n` +
        `其他平台可从源码构建: https://github.com/lyzz0612/1panel-agent-cli`
    );
  }
  const pkg = `${SCOPE}-${entry.suffix}`;
  let pkgJson;
  try {
    pkgJson = require.resolve(`${pkg}/package.json`);
  } catch {
    fail(
      `找不到平台包 ${pkg}。\n` +
        `通常是安装时跳过了 optionalDependencies(--no-optional / --omit=optional),` +
        `或 lockfile 在别的平台生成。重新安装即可:\n` +
        `  npm i -g ${SCOPE}`
    );
  }
  return path.join(path.dirname(pkgJson), "bin", entry.bin);
}

function fail(msg) {
  process.stderr.write(`1panel-agent-cli: ${msg}\n`);
  process.exit(1);
}

const child = spawn(resolveBinary(), process.argv.slice(2), {
  stdio: "inherit",
  windowsHide: false,
});

// 终端里的 Ctrl-C 会同时送到子进程(同一进程组/控制台),父进程只需不先退出。
// SIGTERM/SIGHUP 通常只发给父进程(如容器 stop、CI 取消),要显式转发。
process.on("SIGINT", () => {});
for (const sig of ["SIGTERM", "SIGHUP"]) {
  process.on(sig, () => {
    if (!child.killed) child.kill(sig);
  });
}

child.on("error", (err) => {
  fail(`无法启动 ${err.path || "二进制"}: ${err.message}`);
});

child.on("exit", (code, signal) => {
  if (signal) {
    // 让父进程以同一信号结束,调用方看到的退出状态与直接运行二进制一致
    process.removeAllListeners(signal);
    process.kill(process.pid, signal);
    return;
  }
  process.exit(code ?? 1);
});
