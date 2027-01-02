import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen } from '@testing-library/react';
import type { ForwardedRef, ReactNode } from 'react';
import type { VirtuosoHandle } from 'react-virtuoso';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { DictionaryEntry } from '@shared/types/dictionary';
import { TranslationList } from '@renderer/features/translation/components/TranslationList';

const { scrollToIndex, getWordDetails } = vi.hoisted(() => ({
  scrollToIndex: vi.fn(),
  getWordDetails: vi.fn(),
}));

vi.mock('react-virtuoso', async () => {
  const React = await import('react');

  return {
    Virtuoso: React.forwardRef(function MockVirtuoso(
      {
        totalCount,
        itemContent,
      }: {
        totalCount: number;
        itemContent: (index: number) => ReactNode;
      },
      ref: ForwardedRef<VirtuosoHandle>
    ) {
      React.useImperativeHandle(
        ref,
        () =>
          ({
            scrollToIndex,
          }) as unknown as VirtuosoHandle
      );

      return React.createElement(
        'div',
        null,
        Array.from({ length: totalCount }, (_, index) =>
          React.createElement('div', { key: index }, itemContent(index))
        )
      );
    }),
  };
});

const buildEntry = (
  simplified: string,
  pinyin: string,
  definition: string
): DictionaryEntry => ({
  id: simplified,
  simplified,
  traditional: simplified,
  pinyin,
  definitions: [
    {
      definition,
      sourceDictionaryName: 'Test dictionary',
      dictionaryType: 'system',
      links: [],
    },
  ],
});

describe('TranslationList', () => {
  beforeEach(() => {
    scrollToIndex.mockClear();
    getWordDetails.mockReset();
    getWordDetails.mockReturnValue(new Promise(() => {}));
    window.api = { getWordDetails } as unknown as Window['api'];
  });

  it('When selecting a word, then the list jumps to it instantly', () => {
    const firstEntry = buildEntry('你好', 'nǐ hǎo', 'hello');
    const secondEntry = buildEntry('世界', 'shì jiè', 'world');
    const queryClient = new QueryClient();
    render(
      <QueryClientProvider client={queryClient}>
        <TranslationList
          ocrResult={{ results: [], segmented_text: [] }}
          translations={[firstEntry, secondEntry]}
        />
      </QueryClientProvider>
    );

    fireEvent.click(
      screen.getByRole('button', { name: secondEntry.simplified })
    );

    expect(scrollToIndex).toHaveBeenCalledWith({
      index: 1,
      align: 'center',
      behavior: 'auto',
    });
  });
});
