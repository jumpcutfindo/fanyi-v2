import { act, renderHook } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { useWindowFocus } from './useWindowFocus.hook';

describe('useWindowFocus', () => {
  it('tracks window blur and focus events', () => {
    const { result, unmount } = renderHook(() => useWindowFocus());

    act(() => {
      window.dispatchEvent(new Event('blur'));
    });
    expect(result.current).toBe(false);

    act(() => {
      window.dispatchEvent(new Event('focus'));
    });
    expect(result.current).toBe(true);

    unmount();

    act(() => {
      window.dispatchEvent(new Event('blur'));
    });
    expect(result.current).toBe(true);
  });
});
