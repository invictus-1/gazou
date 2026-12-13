// Usage, in this order:
//   npm run release -- 0.2.0             sets the version, builds Gazou Setup here and commits
//   (sign Gazou-Setup-0.2.0.exe with the suite's key, which makes Gazou-Setup-0.2.0.exe.sig)
//   npm run release -- 0.2.0 notes.md    tags, pushes and publishes both files as a release
// GitHub only runs the tests. Nothing there can sign, so getting into the account isn't enough to
// make an update that installed copies accept.
import { execSync } from 'node:child_process';
import fs from 'node:fs';
import { homedir } from 'node:os';

const [version, notes] = process.argv.slice(2);
const setup = `Gazou-Setup-${version}.exe`;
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

if (notes) {
  if (!fs.existsSync(setup + '.sig') || fs.statSync(setup + '.sig').mtimeMs < fs.statSync(setup).mtimeMs) {
    console.error(`${setup} isn't signed yet.`);
    process.exit(1);
  }
  run(`git tag v${version}`);
  run(`git push origin main v${version}`);
  run(`gh release create v${version} "${setup}" "${setup}.sig" --verify-tag --latest --title "Gazou ${version}" --notes-file "${notes}"`);
  process.exit(0);
}
// Vite doesn't empty a folder whose path holds Japanese letters (seen with Node 24), and everything
// left in dist gets packed into the app.
if (fs.existsSync('dist')) {
  console.error('Move the dist folder away first: old page files in it would be packed into Gazou.');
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

// Without this, the programs would carry this PC's user name in their build paths.
execSync('npm run setup', { stdio: 'inherit', env: { ...process.env, CARGO_ENCODED_RUSTFLAGS: `--remap-path-prefix=${homedir()}=.` } });
for (const file of ['src-tauri/target/release/gazou.exe', 'Gazou Setup.exe']) {
  const text = fs.readFileSync(file, 'latin1').replace(/[\\/]+/g, '/').toLowerCase();
  if (text.includes(homedir().replace(/[\\/]+/g, '/').toLowerCase())) {
    console.error(`${file} contains ${homedir()}.`);
    process.exit(1);
  }
}
fs.copyFileSync('Gazou Setup.exe', setup);

run('git add -A');
// Nothing to commit if the version was set before.
run(`git diff --cached --quiet || git commit -m "Release v${version}"`);
console.log(`\nBuilt ${setup}. Test it, sign it, then run this again with the release notes.`);
