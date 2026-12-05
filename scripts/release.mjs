// Usage: npm run release -- 0.2.0
// Sets the version everywhere it lives, commits, tags v0.2.0 and pushes. GitHub Actions then builds
// Gazou Setup and publishes it as a release, and installed copies of Gazou offer it as an update.
import { execSync } from 'node:child_process';
import fs from 'node:fs';

const version = process.argv[2];
if (!/^\d+\.\d+\.\d+$/.test(version ?? '')) {
  console.error('Usage: npm run release -- <major.minor.patch>, for example: npm run release -- 0.2.0');
  process.exit(1);
}
const run = (cmd) => execSync(cmd, { stdio: 'inherit' });
const out = (cmd) => execSync(cmd, { encoding: 'utf8' }).trim();

if (out('git status --porcelain')) {
  console.error('Commit or stash your changes first, so the release contains exactly what you have committed.');
  process.exit(1);
}
if (out(`git tag --list v${version}`)) {
  console.error(`v${version} already exists.`);
  process.exit(1);
}

const json = (file) => {
  const d = JSON.parse(fs.readFileSync(file, 'utf8'));
  d.version = version;
  fs.writeFileSync(file, JSON.stringify(d, null, 2) + '\n');
};
const cargo = (file) => {
  const s = fs.readFileSync(file, 'utf8');
  // only the [package] version, the first `version = ` line
  fs.writeFileSync(file, s.replace(/^version = "[^"]*"/m, `version = "${version}"`));
};
json('package.json');
json('src-tauri/tauri.conf.json');
json('installer/src-tauri/tauri.conf.json');
cargo('src-tauri/Cargo.toml');
cargo('installer/src-tauri/Cargo.toml');
// keep the lock files' own versions in step (CI builds with --locked, which refuses a stale one)
run(`npm install --package-lock-only --ignore-scripts --no-audit --no-fund`);
run('cargo update --workspace --manifest-path src-tauri/Cargo.toml');
run('cargo update --workspace --manifest-path installer/src-tauri/Cargo.toml');

run('git add -A');
run(`git commit -m "Release v${version}"`);
run(`git tag v${version}`);
run('git push');
run(`git push origin v${version}`);
console.log(`\nPushed v${version}. GitHub Actions is building the installer:\n  https://github.com/invictus-1/gazou/actions`);
