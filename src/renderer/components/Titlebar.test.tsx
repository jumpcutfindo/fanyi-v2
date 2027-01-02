import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { Titlebar } from '@renderer/components/Titlebar';
import { useNavbarStore } from '@renderer/stores/useNavbarStore';
import { useTabStore } from '@renderer/stores/useTabStore';

const windowMocks = vi.hoisted(() => ({
  minimize: vi.fn<() => Promise<void>>(),
  toggleMaximize: vi.fn<() => Promise<void>>(),
  close: vi.fn<() => Promise<void>>(),
  isMaximized: vi.fn<() => Promise<boolean>>(),
  onResized: vi.fn<(handler: () => void) => Promise<() => void>>(),
}));

vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => windowMocks,
}));

function renderTitlebar(systemOs: string) {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  queryClient.setQueryData(['get-system-os'], systemOs);

  return render(
    <QueryClientProvider client={queryClient}>
      <Titlebar />
    </QueryClientProvider>
  );
}

beforeEach(() => {
  vi.clearAllMocks();
  windowMocks.minimize.mockResolvedValue(undefined);
  windowMocks.toggleMaximize.mockResolvedValue(undefined);
  windowMocks.close.mockResolvedValue(undefined);
  windowMocks.isMaximized.mockResolvedValue(false);
  windowMocks.onResized.mockResolvedValue(() => {});
  useNavbarStore.setState({ navbarState: 'screenshot' });
  useTabStore.setState({ tabs: [], activeTab: null, previewTab: null });
});

describe('Titlebar', () => {
  it('When the OS is Windows, then the custom window controls are shown', () => {
    renderTitlebar('windows');

    expect(
      screen.getByRole('button', { name: 'Minimize' })
    ).toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: 'Maximize' })
    ).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Close' })).toBeInTheDocument();
  });

  it('When the OS is macOS, then the custom window controls are hidden', () => {
    renderTitlebar('macos');

    expect(
      screen.queryByRole('button', { name: 'Minimize' })
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole('button', { name: 'Close' })
    ).not.toBeInTheDocument();
  });

  it('When a window control is clicked, then its window action runs', () => {
    renderTitlebar('windows');

    fireEvent.click(screen.getByRole('button', { name: 'Minimize' }));
    fireEvent.click(screen.getByRole('button', { name: 'Maximize' }));
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));

    expect(windowMocks.minimize).toHaveBeenCalledTimes(1);
    expect(windowMocks.toggleMaximize).toHaveBeenCalledTimes(1);
    expect(windowMocks.close).toHaveBeenCalledTimes(1);
  });

  it('When the window becomes maximized, then the toggle button becomes Restore', async () => {
    let resizeHandler: (() => void) | undefined;
    windowMocks.onResized.mockImplementation((handler) => {
      resizeHandler = handler;
      return Promise.resolve(() => {});
    });
    renderTitlebar('windows');

    windowMocks.isMaximized.mockResolvedValue(true);
    await act(async () => {
      resizeHandler?.();
    });

    expect(
      await screen.findByRole('button', { name: 'Restore' })
    ).toBeInTheDocument();
  });
});
