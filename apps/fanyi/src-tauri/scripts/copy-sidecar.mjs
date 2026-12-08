import { execFileSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

/**
 * Copy the packaged Python OCR executable next to `src-tauri` under the
 * target-triple name Tauri expects for `bundle.externalBin`. S2-6 wires the
 * sidecar transport; until then this script is only a build helper.
 */

const scriptDirectory = path.dirname(fileURLToPath(import.meta.url));
const srcTauriDirectory = path.resolve(scriptDirectory, '..');
const appsDirectory = path.resolve(srcTauriDirectory, '..', '..');
const executableExtension = process.platform === 'win32' ? '.exe' : '';

function hostTriple() {
  const rustcOutput = execFileSync('rustc', ['-vV'], { encoding: 'utf8' });
  const hostLine = rustcOutput
    .split(/\r?\n/)
    .find((line) => line.startsWith('host: '));

  if (!hostLine) {
    throw new Error('Could not read the host target triple from `rustc -vV`.');
  }

  return hostLine.slice('host: '.length).trim();
}

function main() {
  const source = path.join(
    appsDirectory,
    'python-ocr',
    'dist',
    `fanyi_ocr${executableExtension}`
  );

  if (!existsSync(source)) {
    throw new Error(
      `Missing OCR executable at ${source}. Run \`pnpm build:ocr\` first.`
    );
  }

  const triple = hostTriple();
  const destinationDirectory = path.join(srcTauriDirectory, 'binaries');
  const destination = path.join(
    destinationDirectory,
    `fanyi_ocr-${triple}${executableExtension}`
  );

  mkdirSync(destinationDirectory, { recursive: true });
  copyFileSync(source, destination);
  console.log(`Copied OCR sidecar to ${destination}`);
}

main();
