import path from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';

const { mockGetPath, mockSetPath } = vi.hoisted(() => ({
  mockGetPath: vi.fn(),
  mockSetPath: vi.fn(),
}));

vi.mock('electron', () => ({
  app: {
    getPath: mockGetPath,
    setPath: mockSetPath,
  },
}));

describe('dev user data path', () => {
  afterEach(() => {
    delete process.env.VITE_DEV_SERVER_URL;
    vi.resetModules();
    vi.clearAllMocks();
  });

  it('puts development data in a fanyi-dev directory', async () => {
    process.env.VITE_DEV_SERVER_URL = 'http://localhost:5173';
    mockGetPath.mockReturnValue(path.join('app-data'));

    await import('./dev-user-data');

    expect(mockGetPath).toHaveBeenCalledWith('appData');
    expect(mockSetPath).toHaveBeenCalledWith(
      'userData',
      path.join('app-data', 'fanyi-dev')
    );
  });

  it('leaves the production user data path untouched', async () => {
    await import('./dev-user-data');

    expect(mockSetPath).not.toHaveBeenCalled();
  });
});
