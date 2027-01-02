export interface WordDetailsQuery {
  simplified: string;
  traditional: string;
}

export interface WordExample {
  text: string;
  translation: string;
}

export interface WordSense {
  definition: string;
  examples: WordExample[];
}

export interface WordReading {
  pinyin: string;
  senses: WordSense[];
}

export interface WordDetailsSource {
  id: string;
  displayLabel: string;
  attribution: string;
  sourceLink: string;
}

export interface WordDetails {
  simplified: string;
  traditional: string | null;
  readings: WordReading[];
  source: WordDetailsSource;
}
