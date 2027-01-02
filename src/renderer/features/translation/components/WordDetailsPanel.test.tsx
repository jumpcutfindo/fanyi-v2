import { fireEvent, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { buildDictionaryEntry } from '../../../../test/data/dictionary';
import {
  buildWordDetails,
  buildWordDetailsSource,
  buildWordReading,
  buildWordSense,
} from '../../../../test/data/wordDetails';
import { renderWordDetailsPanel } from '../../../../test/helpers/renderWordDetailsPanel';

import type { WordDetailsQuery } from '@shared/types/word-details';

const getWordDetails = vi.fn();

beforeEach(() => {
  vi.clearAllMocks();
  window.api = {
    getWordDetails,
    openExternalLink: vi.fn(),
  } as unknown as Window['api'];
});

describe('WordDetailsPanel', () => {
  it('When the close control is clicked, then onClose is called', () => {
    const onClose = vi.fn();
    getWordDetails.mockReturnValue(new Promise(() => {}));
    renderWordDetailsPanel(buildDictionaryEntry(), onClose);

    fireEvent.click(screen.getByRole('button', { name: 'Close word details' }));

    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('When details are loading, then the panel shows a loading status', () => {
    getWordDetails.mockReturnValue(new Promise(() => {}));

    renderWordDetailsPanel(buildDictionaryEntry());

    expect(screen.getByRole('status')).toHaveTextContent(
      'Loading word details...'
    );
  });

  it('When details load with examples, then senses and examples are shown', async () => {
    const details = buildWordDetails();
    const firstSense = details.readings[0].senses[0];
    const firstExample = firstSense.examples[0];
    getWordDetails.mockResolvedValue(details);

    renderWordDetailsPanel(
      buildDictionaryEntry({
        simplified: details.simplified,
        traditional: details.simplified,
      })
    );

    expect(await screen.findByText(firstSense.definition)).toBeInTheDocument();
    expect(screen.getByText(firstExample.text)).toBeInTheDocument();
    expect(screen.getByText(firstExample.translation)).toBeInTheDocument();
  });

  it('When details come from another source, then its attribution and label are shown', async () => {
    const source = buildWordDetailsSource({
      id: 'another-source',
      displayLabel: 'Another Dictionary',
      attribution: 'Examples from Another Dictionary.',
    });
    const details = buildWordDetails({ source });
    getWordDetails.mockResolvedValue(details);
    renderWordDetailsPanel(buildDictionaryEntry());

    expect(await screen.findByText(source.attribution)).toBeInTheDocument();
    expect(
      screen.getByRole('button', {
        name: `View on ${source.displayLabel}`,
      })
    ).toBeInTheDocument();
  });

  it('When a sense has no examples, then only its definition is shown', async () => {
    const sense = buildWordSense({
      definition: 'grievance',
      examples: [],
    });
    const details = buildWordDetails({
      readings: [buildWordReading({ senses: [sense] })],
    });
    getWordDetails.mockResolvedValue(details);
    renderWordDetailsPanel(buildDictionaryEntry());

    expect(await screen.findByText(sense.definition)).toBeInTheDocument();
    expect(screen.queryByText('Do you feel wronged?')).not.toBeInTheDocument();
  });

  it('When the provider finds no details, then the panel shows the not found message', async () => {
    getWordDetails.mockResolvedValue(null);

    renderWordDetailsPanel(buildDictionaryEntry());

    expect(
      await screen.findByText('No details found for this word.')
    ).toBeInTheDocument();
  });

  it('When the lookup fails, then the panel shows unavailable with Retry', async () => {
    getWordDetails.mockRejectedValue(new Error('unavailable'));

    renderWordDetailsPanel(buildDictionaryEntry());

    expect(
      await screen.findByText('Word details are unavailable.')
    ).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Retry' })).toBeInTheDocument();
  });

  it('When Retry is clicked after a failure, then details load', async () => {
    const details = buildWordDetails();
    const firstSense = details.readings[0].senses[0];
    getWordDetails
      .mockRejectedValueOnce(new Error('unavailable'))
      .mockResolvedValueOnce(details);
    renderWordDetailsPanel(buildDictionaryEntry());

    fireEvent.click(await screen.findByRole('button', { name: 'Retry' }));

    expect(await screen.findByText(firstSense.definition)).toBeInTheDocument();
  });

  it('When the selected word changes, then details switch to the new word', async () => {
    const firstDetails = buildWordDetails();
    const firstSense = firstDetails.readings[0].senses[0];
    const secondDetails = buildWordDetails({
      simplified: '高兴',
      traditional: '高興',
      readings: [
        buildWordReading({
          pinyin: 'gāo xìng',
          senses: [buildWordSense({ definition: 'happy', examples: [] })],
        }),
      ],
    });
    const secondSense = secondDetails.readings[0].senses[0];
    getWordDetails.mockImplementation(async (query: WordDetailsQuery) =>
      query.simplified === firstDetails.simplified
        ? firstDetails
        : secondDetails
    );
    const { rerenderPanel } = renderWordDetailsPanel(buildDictionaryEntry());
    await screen.findByText(firstSense.definition);

    rerenderPanel(
      buildDictionaryEntry({
        id: 'entry-2',
        simplified: secondDetails.simplified,
        traditional: secondDetails.traditional ?? secondDetails.simplified,
      })
    );

    expect(await screen.findByText(secondSense.definition)).toBeInTheDocument();
    expect(screen.queryByText(firstSense.definition)).not.toBeInTheDocument();
  });
});
