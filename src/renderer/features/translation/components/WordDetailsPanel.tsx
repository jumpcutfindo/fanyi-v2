import { Loader2, X } from 'lucide-react';
import type { ReactNode } from 'react';

import { useOpenExternalLinkMutation } from '@shared/queries/openExternalLink.mutation';
import { DictionaryEntry } from '@shared/types/dictionary';
import { WordDetails } from '@shared/types/word-details';
import { Button } from '@renderer/components/ui/Button';
import { Separator } from '@renderer/components/ui/Separator';
import { useGetWordDetailsQuery } from '@renderer/features/translation/queries/getWordDetails.query';

interface WordDetailsPanelProps {
  entry: DictionaryEntry;
  onClose: () => void;
}

export function WordDetailsPanel({ entry, onClose }: WordDetailsPanelProps) {
  const { data, isPending, isError, isFetching, refetch } =
    useGetWordDetailsQuery(entry);
  const { mutate: openExternalLink } = useOpenExternalLinkMutation();

  const content = (() => {
    if (isPending || (isError && isFetching)) {
      return (
        <div
          role="status"
          className="text-muted-foreground flex h-full w-full flex-col items-center justify-center gap-2 p-6 text-sm"
        >
          <Loader2 className="size-5 animate-spin" aria-hidden="true" />
          <span>Loading word details...</span>
        </div>
      );
    }

    if (isError) {
      return (
        <div
          role="alert"
          className="flex h-full w-full flex-col items-center justify-center gap-3 p-6 text-center"
        >
          <span className="text-destructive text-sm">
            Word details are unavailable.
          </span>
          <Button variant="secondary" type="button" onClick={() => refetch()}>
            Retry
          </Button>
        </div>
      );
    }

    if (!data) {
      return (
        <div className="text-muted-foreground flex h-full w-full items-center justify-center p-6 text-center text-sm">
          No details found for this word.
        </div>
      );
    }

    return (
      <WordDetailsContent
        details={data}
        onOpenSource={() => openExternalLink(data.source.sourceLink)}
      />
    );
  })();

  return <WordDetailsFrame onClose={onClose}>{content}</WordDetailsFrame>;
}

interface WordDetailsFrameProps {
  children: ReactNode;
  onClose: () => void;
}

function WordDetailsFrame({ children, onClose }: WordDetailsFrameProps) {
  return (
    <aside
      aria-label="Word details"
      className="flex h-full w-full flex-col overflow-hidden"
    >
      <div className="flex shrink-0 justify-end p-2 pb-0">
        <Button
          variant="ghost"
          size="icon"
          type="button"
          className="size-8"
          aria-label="Close word details"
          onClick={onClose}
        >
          <X aria-hidden="true" />
        </Button>
      </div>
      <div className="min-h-0 flex-1 overflow-hidden">{children}</div>
    </aside>
  );
}

interface WordDetailsContentProps {
  details: WordDetails;
  onOpenSource: () => void;
}

function WordDetailsContent({
  details,
  onOpenSource,
}: WordDetailsContentProps) {
  return (
    <div className="flex h-full w-full flex-col gap-4 overflow-y-auto px-4 pb-4">
      <header className="flex flex-col gap-1">
        <h2 className="text-2xl font-semibold">{details.simplified}</h2>
        {details.traditional && details.traditional !== details.simplified ? (
          <span className="text-muted-foreground text-sm">
            {details.traditional}
          </span>
        ) : null}
      </header>

      <div className="flex flex-col gap-4">
        {details.readings.map((reading, readingIndex) => (
          <section
            key={`${reading.pinyin}-${readingIndex}`}
            className="flex flex-col gap-2"
          >
            {reading.pinyin ? (
              <h3 className="text-muted-foreground text-sm font-medium">
                {reading.pinyin}
              </h3>
            ) : null}
            <ol className="flex flex-col gap-3">
              {reading.senses.map((sense, senseIndex) => (
                <li
                  key={`${sense.definition}-${senseIndex}`}
                  className="flex flex-col gap-2"
                >
                  <p className="text-sm">{sense.definition}</p>
                  {sense.examples.length > 0 ? (
                    <ul className="border-border ms-1 flex flex-col gap-2 border-s ps-3">
                      {sense.examples.map((example, exampleIndex) => (
                        <li
                          key={`${example.text}-${exampleIndex}`}
                          className="flex flex-col gap-0.5"
                        >
                          <span className="text-sm">{example.text}</span>
                          <span className="text-muted-foreground text-sm">
                            {example.translation}
                          </span>
                        </li>
                      ))}
                    </ul>
                  ) : null}
                  {senseIndex < reading.senses.length - 1 ? (
                    <Separator />
                  ) : null}
                </li>
              ))}
            </ol>
          </section>
        ))}
      </div>

      <footer className="text-muted-foreground border-border mt-auto flex flex-col gap-1 border-t pt-3 text-xs">
        <span>{details.source.attribution}</span>
        <Button
          variant="link"
          size="sm"
          type="button"
          className="h-auto justify-start p-0 text-xs"
          onClick={onOpenSource}
        >
          View on {details.source.displayLabel}
        </Button>
      </footer>
    </div>
  );
}
