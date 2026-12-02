import path from 'node:path';
import { app } from 'electron';

export const DEV_USER_DATA_DIR_NAME = 'fanyi-dev';

/**
 * Production and development builds share the same Electron userData directory
 * by default, which lets dev runs write to real user data. Dev builds get their
 * own sibling directory under the OS app data folder instead.
 */
export function getDevUserDataPath(appDataPath: string): string {
  return path.join(appDataPath, DEV_USER_DATA_DIR_NAME);
}

// `electron-store` reads `app.getPath('userData')` when a Store is constructed
// at module scope. This module is imported before those services, so setting the
// path here happens early enough. Production keeps the default path.
if (process.env.VITE_DEV_SERVER_URL) {
  app.setPath('userData', getDevUserDataPath(app.getPath('appData')));
}
