import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render } from '@testing-library/react';

import type { DictionaryEntry } from '@shared/types/dictionary';
import { WordDetailsPanel } from '@renderer/features/translation/components/WordDetailsPanel';

export function renderWordDetailsPanel(entry: DictionaryEntry | null) {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });

  const renderPanel = (nextEntry: DictionaryEntry | null) => (
    <QueryClientProvider client={queryClient}>
      <WordDetailsPanel entry={nextEntry} />
    </QueryClientProvider>
  );

  const result = render(renderPanel(entry));

  return {
    ...result,
    rerenderPanel: (nextEntry: DictionaryEntry | null) =>
      result.rerender(renderPanel(nextEntry)),
  };
}
