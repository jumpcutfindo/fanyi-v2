import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import type { ForwardedRef, ReactNode } from 'react';
import type { VirtuosoHandle } from 'react-virtuoso';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { buildWordDetailsForEntry } from '../../../../test/data/wordDetails';

import { DictionaryEntry } from '@shared/types/dictionary';
import type { WordDetailsQuery } from '@shared/types/word-details';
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

function renderTranslationList(translations: DictionaryEntry[]) {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });

  return render(
    <QueryClientProvider client={queryClient}>
      <TranslationList
        ocrResult={{ results: [], segmented_text: [] }}
        translations={translations}
      />
    </QueryClientProvider>
  );
}

describe('TranslationList', () => {
  beforeEach(() => {
    scrollToIndex.mockClear();
    getWordDetails.mockReset();
    getWordDetails.mockReturnValue(new Promise(() => {}));
    window.api = { getWordDetails } as unknown as Window['api'];
  });

  it('When selecting a word, then the list jumps to it and opens details', () => {
    const firstEntry = buildEntry('你好', 'nǐ hǎo', 'hello');
    const secondEntry = buildEntry('世界', 'shì jiè', 'world');
    renderTranslationList([firstEntry, secondEntry]);

    fireEvent.click(
      screen.getByRole('button', { name: secondEntry.simplified })
    );

    expect(scrollToIndex).toHaveBeenCalledWith({
      index: 1,
      align: 'center',
      behavior: 'auto',
    });
    expect(
      screen.getByRole('button', { name: 'Close word details' })
    ).toBeInTheDocument();
  });

  it('When nothing is selected, then no panel or placeholder is shown', () => {
    renderTranslationList([buildEntry('你好', 'nǐ hǎo', 'hello')]);

    expect(
      screen.queryByRole('complementary', { name: 'Word details' })
    ).not.toBeInTheDocument();
    expect(
      screen.queryByText('Select a word to view its details.')
    ).not.toBeInTheDocument();
    expect(getWordDetails).not.toHaveBeenCalled();
  });

  it('When a definition entry is clicked, then the details panel opens', async () => {
    const entry = buildEntry('你好', 'nǐ hǎo', 'hello');
    const details = buildWordDetailsForEntry(entry, 'hello details');
    getWordDetails.mockResolvedValue(details);
    renderTranslationList([entry]);

    fireEvent.click(screen.getByRole('button', { name: /hello/ }));

    expect(await screen.findByText('hello details')).toBeInTheDocument();
    expect(
      screen.getByRole('complementary', { name: 'Word details' })
    ).toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: 'Close word details' })
    ).toBeInTheDocument();
  });

  it('When a different entry is clicked, then the open panel updates', async () => {
    const firstEntry = buildEntry('你好', 'nǐ hǎo', 'hello');
    const secondEntry = buildEntry('世界', 'shì jiè', 'world');
    const firstDetails = buildWordDetailsForEntry(firstEntry, 'hello details');
    const secondDetails = buildWordDetailsForEntry(
      secondEntry,
      'world details'
    );
    getWordDetails.mockImplementation(async (query: WordDetailsQuery) =>
      query.simplified === firstEntry.simplified ? firstDetails : secondDetails
    );
    renderTranslationList([firstEntry, secondEntry]);
    fireEvent.click(screen.getByRole('button', { name: /hello/ }));
    await screen.findByText('hello details');

    fireEvent.click(screen.getByRole('button', { name: /world/ }));

    expect(await screen.findByText('world details')).toBeInTheDocument();
    expect(screen.queryByText('hello details')).not.toBeInTheDocument();
    expect(
      screen.getByRole('complementary', { name: 'Word details' })
    ).toBeInTheDocument();
  });

  it('When the panel is closed, then it hides without an empty placeholder', async () => {
    const entry = buildEntry('你好', 'nǐ hǎo', 'hello');
    getWordDetails.mockResolvedValue(
      buildWordDetailsForEntry(entry, 'hello details')
    );
    renderTranslationList([entry]);
    fireEvent.click(screen.getByRole('button', { name: /hello/ }));
    await screen.findByText('hello details');

    fireEvent.click(screen.getByRole('button', { name: 'Close word details' }));

    await waitFor(() =>
      expect(
        screen.queryByRole('complementary', { name: 'Word details' })
      ).not.toBeInTheDocument()
    );
    expect(screen.queryByText('hello details')).not.toBeInTheDocument();
    expect(
      screen.queryByText('Select a word to view its details.')
    ).not.toBeInTheDocument();
  });

  it('When an entry is clicked again after closing, then the panel reopens', async () => {
    const entry = buildEntry('你好', 'nǐ hǎo', 'hello');
    getWordDetails.mockResolvedValue(
      buildWordDetailsForEntry(entry, 'hello details')
    );
    renderTranslationList([entry]);
    fireEvent.click(screen.getByRole('button', { name: /hello/ }));
    await screen.findByText('hello details');
    fireEvent.click(screen.getByRole('button', { name: 'Close word details' }));
    await waitFor(() =>
      expect(
        screen.queryByRole('complementary', { name: 'Word details' })
      ).not.toBeInTheDocument()
    );

    fireEvent.click(screen.getByRole('button', { name: /hello/ }));

    expect(
      await screen.findByRole('complementary', { name: 'Word details' })
    ).toBeInTheDocument();
    expect(screen.getByText('hello details')).toBeInTheDocument();
  });

  it('When Escape is pressed while open, then the panel closes', async () => {
    const entry = buildEntry('你好', 'nǐ hǎo', 'hello');
    getWordDetails.mockResolvedValue(
      buildWordDetailsForEntry(entry, 'hello details')
    );
    renderTranslationList([entry]);
    fireEvent.click(screen.getByRole('button', { name: /hello/ }));
    await screen.findByText('hello details');

    fireEvent.keyDown(window, { key: 'Escape' });

    await waitFor(() =>
      expect(
        screen.queryByRole('complementary', { name: 'Word details' })
      ).not.toBeInTheDocument()
    );
    expect(screen.queryByText('hello details')).not.toBeInTheDocument();
  });
});
