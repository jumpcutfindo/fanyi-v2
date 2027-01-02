import { describe, expect, it } from 'vitest';
import tauriConfigJson from './tauri/tauri.conf.json';

type TauriConfig = {
  bundle: {
    targets: string[];
    externalBin?: string[];
    resources: Record<string, string>;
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

const tauriConfig = tauriConfigJson as unknown as TauriConfig;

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

  it('bundles the CEDICT dictionary, OCR models, and notices with no external OCR binary', () => {
    expect(tauriConfig.bundle.targets).toEqual(['nsis']);
    expect(tauriConfig.bundle.externalBin).toBeUndefined();
    expect(tauriConfig.bundle.resources).toEqual({
      '../../public/cedict_ts.u8': 'cedict_ts.u8',
      'resources/THIRD-PARTY-NOTICES.md': 'THIRD-PARTY-NOTICES.md',
      'resources/licenses/LICENSE-APACHE-2.0.txt':
        'licenses/LICENSE-APACHE-2.0.txt',
      'resources/licenses/LICENSE-MIT-jieba-rs.txt':
        'licenses/LICENSE-MIT-jieba-rs.txt',
      'resources/licenses/LICENSE-MIT-pinyin_pro.txt':
        'licenses/LICENSE-MIT-pinyin_pro.txt',
      'resources/licenses/LICENSE-MIT-frizbee.txt':
        'licenses/LICENSE-MIT-frizbee.txt',
      'resources/licenses/LICENSE-MIT-log.txt': 'licenses/LICENSE-MIT-log.txt',
      'resources/licenses/LICENSE-MIT-tauri-plugin-log.txt':
        'licenses/LICENSE-MIT-tauri-plugin-log.txt',
      'resources/ocr/v6-small/PP-OCRv6_small_det.mnn':
        'ocr/v6-small/PP-OCRv6_small_det.mnn',
      'resources/ocr/v6-small/PP-OCRv6_small_rec.mnn':
        'ocr/v6-small/PP-OCRv6_small_rec.mnn',
      'resources/ocr/v6-small/ppocr_keys_v6_small.txt':
        'ocr/v6-small/ppocr_keys_v6_small.txt',
    });
  });
});
