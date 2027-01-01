import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

type TauriConfig = {
  bundle: {
    windows: {
      webviewInstallMode: { type: string; silent: boolean };
      nsis: {
        installMode: string;
        installerIcon: string;
        uninstallerIcon: string;
      };
    };
  };
};

const tauriConfig = JSON.parse(
  readFileSync(resolve(process.cwd(), 'src-tauri/tauri.conf.json'), 'utf8')
) as TauriConfig;

describe('Tauri packaging', () => {
  it('configures a current-user NSIS installer with the Fanyi icon', () => {
    const expectedWindows = {
      webviewInstallMode: { type: 'downloadBootstrapper', silent: true },
      nsis: {
        installMode: 'currentUser',
        installerIcon: 'icons/icon.ico',
        uninstallerIcon: 'icons/icon.ico',
      },
    };

    const windows = tauriConfig.bundle.windows;

    expect(windows).toEqual(expectedWindows);
  });
});
