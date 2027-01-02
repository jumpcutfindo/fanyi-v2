import type { DictionaryEntry } from '@shared/types/dictionary';
import type {
  WordDetails,
  WordDetailsSource,
  WordExample,
  WordReading,
  WordSense,
} from '@shared/types/word-details';

export function buildWordExample(
  overrides: Partial<WordExample> = {}
): WordExample {
  return {
    text: '你觉得委屈吗？',
    translation: 'Do you feel wronged?',
    ...overrides,
  };
}

export function buildWordSense(overrides: Partial<WordSense> = {}): WordSense {
  return {
    definition: 'to feel wronged',
    examples: [buildWordExample()],
    ...overrides,
  };
}

export function buildWordReading(
  overrides: Partial<WordReading> = {}
): WordReading {
  return {
    pinyin: 'wěi qu',
    senses: [buildWordSense()],
    ...overrides,
  };
}

export function buildWordDetailsSource(
  overrides: Partial<WordDetailsSource> = {}
): WordDetailsSource {
  return {
    id: 'otterdict',
    displayLabel: 'OtterDict',
    attribution:
      'CC-CEDICT / OtterDict. Examples from OtterDict (may be generated).',
    sourceLink: 'https://otterdict.com/en/word/%E5%A7%94%E5%B1%88',
    ...overrides,
  };
}

export function buildWordDetails(
  overrides: Partial<WordDetails> = {}
): WordDetails {
  return {
    simplified: '委屈',
    traditional: null,
    readings: [
      buildWordReading({
        senses: [
          buildWordSense({
            definition: 'to feel wronged',
            examples: [
              buildWordExample({
                text: '你觉得委屈吗？',
                translation: 'Do you feel wronged?',
              }),
            ],
          }),
          buildWordSense({
            definition: 'grievance',
            examples: [
              buildWordExample({
                text: '他心里感到很委屈。',
                translation: 'He felt deeply wronged in his heart.',
              }),
            ],
          }),
          buildWordSense({
            definition: 'to cause sb to feel wronged',
            examples: [
              buildWordExample({
                text: '你委屈我了。',
                translation: 'You made me feel wronged.',
              }),
            ],
          }),
        ],
      }),
    ],
    source: buildWordDetailsSource(),
    ...overrides,
  };
}

export function buildWordDetailsForEntry(
  entry: DictionaryEntry,
  definition: string
): WordDetails {
  return buildWordDetails({
    simplified: entry.simplified,
    traditional: entry.traditional,
    readings: [
      buildWordReading({
        pinyin: entry.pinyin,
        senses: [buildWordSense({ definition, examples: [] })],
      }),
    ],
  });
}
