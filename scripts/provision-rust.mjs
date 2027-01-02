import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  realpathSync,
  renameSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

/**
 * Provision pinned dependencies for building the Tauri native OCR service:
 *  - MNN prebuilt static runtime (include/ and lib/) for ocr-rs
 *  - libclang shared library for bindgen (pinned PyPI wheel on Windows, system
 *    package on Linux/macOS)
 *  - PP-OCRv6 small model files into the Tauri resources tree (gitignored;
 *    checksums and third-party notice metadata stay tracked)
 *
 * Native build inputs land under the gitignored
 * src/tauri/.rust-deps tree where the repo-root .cargo/config.toml
 * points MNN_LIB_DIR, MNN_INCLUDE_DIR, and LIBCLANG_PATH. Re-running is cheap
 * and idempotent.
 */

const scriptDirectory = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(scriptDirectory, '..');
const rustDepsDirectory = join(repoRoot, 'src', 'tauri', '.rust-deps');
const downloadsDirectory = join(rustDepsDirectory, 'downloads');
const mnnDirectory = join(rustDepsDirectory, 'mnn');
const libclangDirectory = join(rustDepsDirectory, 'libclang');

// zibo-chen/MNN-Prebuilds release `dev`. The tag is mutable upstream, so each
// asset is pinned by SHA-256 and verified after every download.
const MNN_PREBUILT_BASE_URL =
  'https://github.com/zibo-chen/MNN-Prebuilds/releases/download/dev';
const MNN_ASSETS = {
  'win32-x64': {
    archive: 'mnn-dev-windows-x86_64.zip',
    sha256: '24166165d7451423aef3ebe6694651bad117bcdfc32261652b8f8275961ab91a',
  },
  'linux-x64': {
    archive: 'mnn-dev-linux-x86_64.tar.gz',
    sha256: '0692b88f2a4caa4c1a3793bf93c84317e1f999e515102c91ddc278aa18b2a4df',
  },
  'darwin-x64': {
    archive: 'mnn-dev-macos-universal.tar.gz',
    sha256: '61e0f340b062cae44d0995610c90ad46b9609839f02854b61f4164ea91698bbd',
  },
  'darwin-arm64': {
    archive: 'mnn-dev-macos-universal.tar.gz',
    sha256: '61e0f340b062cae44d0995610c90ad46b9609839f02854b61f4164ea91698bbd',
  },
};

// Prebuilt libclang 18.1.1 wheel (win_amd64) extracted for bindgen on Windows;
// it is unpacked directly with tar and needs no extra runtime.
const LIBCLANG_WHEEL_URL =
  'https://files.pythonhosted.org/packages/0b/2d/3f480b1e1d31eb3d6de5e3ef641954e5c67430d5ac93b7fa7e07589576c7/libclang-18.1.1-py2.py3-none-win_amd64.whl';
const LIBCLANG_WHEEL_SHA256 =
  '4dd2d3b82fab35e2bf9ca717d7b63ac990a3519c7e312f19fa8e86dcc712f7fb';

// PP-OCRv6 small MNN models converted by ocr-rs, pinned to the v2.4.1 commit
// (d7d4e4f...). SHA-256 values mirror resources/ocr/v6-small/SHA256SUMS.
const OCR_MODELS_DIRECTORY = join(
  repoRoot,
  'src',
  'tauri',
  'resources',
  'ocr',
  'v6-small'
);
const OCR_MODEL_BASE_URL =
  'https://raw.githubusercontent.com/zibo-chen/ocr-rs/d7d4e4f2f5cebea6d1423fa85fcb5962eb73b38b/models';
const OCR_MODELS = [
  {
    fileName: 'PP-OCRv6_small_det.mnn',
    sha256: '2c6277abbbddb4c77a790f4650cdd7f8ab33512db38fac372ed5471538070619',
  },
  {
    fileName: 'PP-OCRv6_small_rec.mnn',
    sha256: 'ed59cc294fe2d564bd64f929b5356b70abd0977f99e7e60e3b08cfeef4ef72be',
  },
  {
    fileName: 'ppocr_keys_v6_small.txt',
    sha256: 'b5f2bfe2bdd9448429e3e82b51c789775d9b42f2403d082b00662eb77e401c5d',
  },
];

function platformKey() {
  return `${process.platform}-${process.arch}`;
}

function sha256File(path) {
  return createHash('sha256').update(readFileSync(path)).digest('hex');
}

async function downloadVerified(url, destination, expectedSha256) {
  if (existsSync(destination) && sha256File(destination) === expectedSha256) {
    return;
  }

  mkdirSync(dirname(destination), { recursive: true });
  const response = await fetch(url, {
    headers: { 'User-Agent': 'fanyi-provision-rust' },
    redirect: 'follow',
  });
  if (!response.ok) {
    throw new Error(`Failed to download ${url}: HTTP ${response.status}`);
  }

  const bytes = Buffer.from(await response.arrayBuffer());
  const actualSha256 = createHash('sha256').update(bytes).digest('hex');
  if (actualSha256 !== expectedSha256) {
    throw new Error(
      `Checksum mismatch for ${url}: expected ${expectedSha256}, got ${actualSha256}`
    );
  }
  writeFileSync(destination, bytes);
}

function tarExecutable() {
  if (process.platform === 'win32') {
    // Windows ships bsdtar, which can extract the zip archives above. PATH may
    // resolve to GNU tar (for example, from Git Bash), which cannot read zip.
    const systemTar = join(
      process.env.SystemRoot ?? 'C:\\Windows',
      'System32',
      'tar.exe'
    );
    if (existsSync(systemTar)) {
      return systemTar;
    }
  }
  return 'tar';
}

function extractArchive(archivePath, stagingDirectory) {
  // Run from the staging directory with a relative archive path. GNU tar on
  // Windows parses an absolute `C:\...` argument as a remote host, and the
  // relative path works the same with bsdtar and Unix tar.
  const archiveFromStaging = relative(stagingDirectory, archivePath).replaceAll(
    '\\',
    '/'
  );
  execFileSync(tarExecutable(), ['-xf', archiveFromStaging], {
    cwd: stagingDirectory,
    stdio: 'pipe',
  });
}

function findFileByName(directory, fileName) {
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    const path = join(directory, entry.name);
    if (entry.isDirectory()) {
      const nested = findFileByName(path, fileName);
      if (nested) {
        return nested;
      }
    } else if (entry.name === fileName) {
      return path;
    }
  }
  return undefined;
}

function findExtractedRoot(stagingDirectory) {
  const entries = readdirSync(stagingDirectory, { withFileTypes: true });
  for (const entry of entries) {
    if (!entry.isDirectory()) {
      continue;
    }
    const candidate = join(stagingDirectory, entry.name);
    if (
      existsSync(join(candidate, 'include')) &&
      existsSync(join(candidate, 'lib'))
    ) {
      return candidate;
    }
  }
  if (
    existsSync(join(stagingDirectory, 'include')) &&
    existsSync(join(stagingDirectory, 'lib'))
  ) {
    return stagingDirectory;
  }
  throw new Error(
    `Could not find include/lib in archive at ${stagingDirectory}`
  );
}

async function ensureMnnPrebuilt() {
  const key = platformKey();
  const asset = MNN_ASSETS[key];
  if (!asset) {
    throw new Error(
      `No pinned MNN prebuilt is configured for ${key}. Add one in scripts/provision-rust.mjs.`
    );
  }

  const stamp = `${asset.archive}:${asset.sha256}`;
  const markerPath = join(mnnDirectory, '.provisioned');
  const requiredLibrary = process.platform === 'win32' ? 'MNN.lib' : 'libMNN.a';
  if (
    existsSync(markerPath) &&
    readFileSync(markerPath, 'utf8').trim() === stamp &&
    existsSync(join(mnnDirectory, 'include', 'MNN', 'Interpreter.hpp')) &&
    existsSync(join(mnnDirectory, 'lib', requiredLibrary))
  ) {
    return;
  }

  const archivePath = join(downloadsDirectory, asset.archive);
  await downloadVerified(
    `${MNN_PREBUILT_BASE_URL}/${asset.archive}`,
    archivePath,
    asset.sha256
  );

  const stagingDirectory = join(
    rustDepsDirectory,
    `.mnn-staging-${process.pid}-${Date.now()}`
  );
  rmSync(stagingDirectory, { recursive: true, force: true });
  mkdirSync(stagingDirectory, { recursive: true });
  try {
    extractArchive(archivePath, stagingDirectory);
    const extractedRoot = findExtractedRoot(stagingDirectory);
    const libraryDirectory = join(extractedRoot, 'lib');
    if (process.platform === 'win32') {
      // ocr-rs links `static=MNN`; the archive ships both the static library
      // and a DLL import library, so point MNN.lib at the static one and drop
      // the DLL.
      const staticLibrary = join(libraryDirectory, 'MNN_static.lib');
      if (!existsSync(staticLibrary)) {
        throw new Error(`Missing ${staticLibrary} in MNN prebuilt archive`);
      }
      copyFileSync(staticLibrary, join(libraryDirectory, 'MNN.lib'));
      rmSync(join(libraryDirectory, 'MNN.dll'), { force: true });
    } else {
      // Force static linking; archives also contain libMNN.so/libMNN.dylib.
      rmSync(join(libraryDirectory, 'libMNN.so'), { force: true });
      rmSync(join(libraryDirectory, 'libMNN.dylib'), { force: true });
      if (!existsSync(join(libraryDirectory, 'libMNN.a'))) {
        throw new Error(
          `Missing ${join(libraryDirectory, 'libMNN.a')} in MNN prebuilt archive`
        );
      }
    }

    rmSync(mnnDirectory, { recursive: true, force: true });
    renameSync(extractedRoot, mnnDirectory);
    writeFileSync(join(mnnDirectory, '.provisioned'), `${stamp}\n`);
    console.log(`[provision-rust] MNN prebuilt ready (${key})`);
  } finally {
    rmSync(stagingDirectory, { recursive: true, force: true });
  }
}

async function ensureLibclangWindows() {
  const dllPath = join(libclangDirectory, 'libclang.dll');
  const markerPath = join(libclangDirectory, '.provisioned');
  if (
    existsSync(dllPath) &&
    existsSync(markerPath) &&
    readFileSync(markerPath, 'utf8').trim() === LIBCLANG_WHEEL_SHA256
  ) {
    return;
  }

  const wheelName = LIBCLANG_WHEEL_URL.split('/').pop();
  const wheelPath = join(downloadsDirectory, wheelName);
  await downloadVerified(LIBCLANG_WHEEL_URL, wheelPath, LIBCLANG_WHEEL_SHA256);

  const stagingDirectory = join(
    rustDepsDirectory,
    `.libclang-staging-${process.pid}-${Date.now()}`
  );
  rmSync(stagingDirectory, { recursive: true, force: true });
  mkdirSync(stagingDirectory, { recursive: true });
  try {
    extractArchive(wheelPath, stagingDirectory);
    const extractedDll = findFileByName(stagingDirectory, 'libclang.dll');
    if (!extractedDll) {
      throw new Error(`libclang wheel did not contain libclang.dll`);
    }
    rmSync(libclangDirectory, { recursive: true, force: true });
    mkdirSync(libclangDirectory, { recursive: true });
    copyFileSync(extractedDll, dllPath);
    writeFileSync(markerPath, `${LIBCLANG_WHEEL_SHA256}\n`);
    console.log(
      '[provision-rust] libclang ready (pinned PyPI libclang 18.1.1 wheel)'
    );
  } finally {
    rmSync(stagingDirectory, { recursive: true, force: true });
  }
}

function isDirectory(path) {
  try {
    return statSync(path).isDirectory();
  } catch {
    return false;
  }
}

function findLibclangInDirectory(directory) {
  if (!isDirectory(directory)) {
    return undefined;
  }
  const names = readdirSync(directory).filter((name) => {
    if (process.platform === 'darwin') {
      return name === 'libclang.dylib';
    }
    return /^libclang(?:-\d+(?:\.\d+)*)?\.so(?:\.\d+(?:\.\d+)*)?$/.test(name);
  });
  if (names.length === 0) {
    return undefined;
  }
  const preferred =
    names.find((name) => name === 'libclang.so' || name === 'libclang.dylib') ??
    names.sort().at(-1);
  return join(directory, preferred);
}

function systemLibclangSearchDirectories() {
  const directories = [];
  if (process.env.LIBCLANG_PATH) {
    directories.push(process.env.LIBCLANG_PATH);
  }

  if (process.platform === 'linux') {
    for (const base of ['/usr/lib', '/usr/local/lib', '/usr/lib64']) {
      if (!isDirectory(base)) {
        continue;
      }
      const llvmDirectories = readdirSync(base)
        .filter((name) => name.startsWith('llvm-'))
        .sort()
        .reverse();
      for (const name of llvmDirectories) {
        directories.push(join(base, name, 'lib'));
      }
    }
    directories.push(
      '/usr/lib/x86_64-linux-gnu',
      '/usr/lib/aarch64-linux-gnu',
      '/usr/lib64',
      '/usr/lib',
      '/usr/local/lib'
    );
  } else if (process.platform === 'darwin') {
    directories.push(
      '/opt/homebrew/opt/llvm/lib',
      '/usr/local/opt/llvm/lib',
      '/Library/Developer/CommandLineTools/usr/lib',
      '/Applications/Xcode.app/Contents/Developer/Toolchains/XcodeDefault.xctoolchain/usr/lib'
    );
  }

  try {
    const prefix = execFileSync('llvm-config', ['--prefix'], {
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'ignore'],
    }).trim();
    if (prefix) {
      directories.push(join(prefix, 'lib'), join(prefix, 'lib64'));
    }
  } catch {
    // llvm-config is optional; other search paths still apply.
  }

  return directories;
}

function ensureLibclangUnix() {
  const fileName =
    process.platform === 'darwin' ? 'libclang.dylib' : 'libclang.so';
  const destination = join(libclangDirectory, fileName);
  if (existsSync(destination)) {
    return;
  }

  const found = systemLibclangSearchDirectories()
    .map(findLibclangInDirectory)
    .find((candidate) => candidate !== undefined);
  if (!found) {
    throw new Error(
      [
        `libclang was not found for ${process.platform}/${process.arch}.`,
        process.platform === 'linux'
          ? 'Install libclang-dev (Ubuntu: sudo apt-get install libclang-dev) or set LIBCLANG_PATH.'
          : 'Install LLVM (for example: brew install llvm) or set LIBCLANG_PATH.',
      ].join(' ')
    );
  }

  mkdirSync(libclangDirectory, { recursive: true });
  rmSync(destination, { force: true });
  const realPath = realpathSync(found);
  try {
    symlinkSync(realPath, destination);
  } catch {
    copyFileSync(realPath, destination);
  }
  console.log(`[provision-rust] libclang ready (${found})`);
}

async function ensureOcrModels() {
  mkdirSync(OCR_MODELS_DIRECTORY, { recursive: true });
  for (const model of OCR_MODELS) {
    const destination = join(OCR_MODELS_DIRECTORY, model.fileName);
    await downloadVerified(
      `${OCR_MODEL_BASE_URL}/${model.fileName}`,
      destination,
      model.sha256
    );
  }
  console.log('[provision-rust] PP-OCRv6 small models ready');
}

async function main() {
  mkdirSync(rustDepsDirectory, { recursive: true });
  await ensureMnnPrebuilt();
  if (process.platform === 'win32') {
    await ensureLibclangWindows();
  } else {
    ensureLibclangUnix();
  }
  await ensureOcrModels();
}

main().catch((error) => {
  console.error(`[provision-rust] ${error.message}`);
  process.exitCode = 1;
});
