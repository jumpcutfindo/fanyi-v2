import { useQuery } from '@tanstack/react-query';

import { DictionaryEntry } from '@shared/types/dictionary';
import { WordDetails, WordDetailsQuery } from '@shared/types/word-details';

const wordDetailsQueryKey = (query: WordDetailsQuery) =>
  ['word-details', query.simplified, query.traditional] as const;

export function useGetWordDetailsQuery(entry: DictionaryEntry) {
  const query: WordDetailsQuery = {
    simplified: entry.simplified,
    traditional: entry.traditional,
  };

  return useQuery<WordDetails | null>({
    queryKey: wordDetailsQueryKey(query),
    queryFn: () => window.api.getWordDetails(query),
    retry: false,
  });
}
