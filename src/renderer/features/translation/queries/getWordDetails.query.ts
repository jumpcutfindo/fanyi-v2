import { useQuery } from '@tanstack/react-query';

import { DictionaryEntry } from '@shared/types/dictionary';
import { WordDetails, WordDetailsQuery } from '@shared/types/word-details';

const wordDetailsQueryKey = (query: WordDetailsQuery | null) =>
  [
    'word-details',
    query?.simplified ?? null,
    query?.traditional ?? null,
  ] as const;

export function useGetWordDetailsQuery(entry: DictionaryEntry | null) {
  const query: WordDetailsQuery | null = entry
    ? { simplified: entry.simplified, traditional: entry.traditional }
    : null;

  return useQuery<WordDetails | null>({
    queryKey: wordDetailsQueryKey(query),
    queryFn: () => {
      if (!query) {
        return Promise.resolve(null);
      }
      return window.api.getWordDetails(query);
    },
    enabled: query !== null,
    retry: false,
  });
}
