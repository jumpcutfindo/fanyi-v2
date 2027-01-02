import type { DictionaryEntry } from '@shared/types/dictionary';

export function buildDictionaryEntry(
  overrides: Partial<DictionaryEntry> = {}
): DictionaryEntry {
  return {
    id: 'entry-1',
    simplified: '委屈',
    traditional: '委屈',
    pinyin: 'wěi qu',
    definitions: [
      {
        definition: 'to feel wronged',
        sourceDictionaryName: 'Default (CEDICT)',
        dictionaryType: 'system',
        links: [],
      },
    ],
    ...overrides,
  };
}
