#!/usr/bin/env node
// 生成 6 个 npm 包目录:5 个平台包 + 1 个主包。
//
//   node npm/build.mjs --version 2.0.1 --bin-dir dist/bin --out dist/npm
//
// --bin-dir 下应有 <target>/<bin>(target 见 platforms.json)。
// 输出 <out>/<目录>/package.json …,以及 <out>/publish-order.txt:
// 平台包在前、主包最后,发布时按此顺序。
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync, chmodSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "..");

const { values: args } = parseArgs({
  options: {
    version: { type: "string" },
    "bin-dir": { type: "string" },
    out: { type: "string" },
  },
});

const version = (args.version || "").replace(/^v/, "");
if (!/^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/.test(version)) {
  throw new Error(`--version 不是合法 semver: ${JSON.stringify(args.version)}`);
}
if (!args["bin-dir"] || !args.out) throw new Error("需要 --bin-dir 与 --out");

const binDir = resolve(args["bin-dir"]);
const outDir = resolve(args.out);
const platforms = JSON.parse(readFileSync(join(here, "platforms.json"), "utf8"));

const SCOPE = "@lyzz0612/1panel-agent-cli";
const common = {
  version,
  license: "MIT",
  homepage: "https://github.com/lyzz0612/1panel-agent-cli#readme",
  repository: { type: "git", url: "git+https://github.com/lyzz0612/1panel-agent-cli.git" },
  bugs: { url: "https://github.com/lyzz0612/1panel-agent-cli/issues" },
  publishConfig: { access: "public" },
};

rmSync(outDir, { recursive: true, force: true });
mkdirSync(outDir, { recursive: true });

const writeJson = (file, obj) => writeFileSync(file, JSON.stringify(obj, null, 2) + "\n");
const order = [];

for (const p of platforms) {
  const name = `${SCOPE}-${p.suffix}`;
  const dir = join(outDir, p.suffix);
  const src = join(binDir, p.target, p.bin);
  if (!existsSync(src) || !statSync(src).isFile()) throw new Error(`缺少二进制: ${src}`);

  mkdirSync(join(dir, "bin"), { recursive: true });
  cpSync(src, join(dir, "bin", p.bin));
  chmodSync(join(dir, "bin", p.bin), 0o755);

  // 注意:不写 libc。Linux 只发 musl 静态二进制,glibc 宿主同样能跑;
  // 写了 libc:["musl"] 会让 glibc 机器上的包管理器跳过这个包。
  writeJson(join(dir, "package.json"), {
    name,
    description: `1panel-agent-cli 的 ${p.os}-${p.cpu} 二进制(由 ${SCOPE} 自动选用,勿直接安装)`,
    ...common,
    os: [p.os],
    cpu: [p.cpu],
    files: ["bin"],
    preferUnplugged: true,
  });
  writeFileSync(
    join(dir, "README.md"),
    `# ${name}\n\n[${SCOPE}](https://www.npmjs.com/package/${SCOPE}) 的 ${p.os}-${p.cpu} 平台二进制,请安装主包:\n\n\`\`\`sh\nnpm i -g ${SCOPE}\n\`\`\`\n`
  );
  order.push(p.suffix);
}

const mainDir = join(outDir, "main");
mkdirSync(mainDir, { recursive: true });
cpSync(join(here, "cli.js"), join(mainDir, "cli.js"));
cpSync(join(here, "platforms.json"), join(mainDir, "platforms.json"));
cpSync(join(root, "README.md"), join(mainDir, "README.md"));
writeJson(join(mainDir, "package.json"), {
  name: SCOPE,
  description: "Agent-oriented CLI + skill for managing 1Panel v2 panels via the official API",
  ...common,
  keywords: ["1panel", "cli", "agent", "skill", "devops"],
  bin: { "1panel-agent-cli": "cli.js" },
  files: ["cli.js", "platforms.json"],
  engines: { node: ">=16" },
  optionalDependencies: Object.fromEntries(platforms.map((p) => [`${SCOPE}-${p.suffix}`, version])),
});
order.push("main");

writeFileSync(join(outDir, "publish-order.txt"), order.join("\n") + "\n");
console.log(`生成 ${order.length} 个包 @ ${version} → ${outDir}`);
for (const d of order) console.log(`  ${JSON.parse(readFileSync(join(outDir, d, "package.json"), "utf8")).name}`);
