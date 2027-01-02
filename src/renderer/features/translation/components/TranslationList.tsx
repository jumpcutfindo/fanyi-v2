import { MessageSquareMore, MessageSquareWarning } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { Panel, PanelGroup, PanelResizeHandle } from 'react-resizable-panels';
import { Virtuoso, VirtuosoHandle } from 'react-virtuoso';

import { DictionaryEntry } from '@shared/types/dictionary';
import { OcrResult } from '@shared/types/ocr';
import { DictionaryEntryCard } from '@renderer/components/DictionaryEntryCard';
import { Button } from '@renderer/components/ui/Button';
import { ExternalTranslation } from '@renderer/features/translation/components/ExternalTranslation';
import { cn } from '@renderer/lib/utils';

const HIGHLIGHT_DURATION_MS = 1500;

interface TranslationListProps {
  ocrResult: OcrResult;
  translations: DictionaryEntry[];
}

export function TranslationList({ translations }: TranslationListProps) {
  const virtuosoRef = useRef<VirtuosoHandle>(null);
  const highlightTimeoutRef = useRef<ReturnType<typeof setTimeout> | null>(
    null
  );

  const uniqueEntries = useMemo(
    () => [...new Set(translations)],
    [translations]
  );

  const [activeWord, setActiveWord] = useState<string | null>(null);
  const [hoveredWord, setHoveredWord] = useState<DictionaryEntry | null>(null);
  const [selectedEntry, setSelectedEntry] = useState<DictionaryEntry | null>(
    null
  );
  const [highlightedIndex, setHighlightedIndex] = useState<number | null>(null);

  useEffect(() => {
    return () => {
      if (highlightTimeoutRef.current) {
        clearTimeout(highlightTimeoutRef.current);
      }
    };
  }, []);

  const scrollToEntry = (index: number) => {
    virtuosoRef.current?.scrollToIndex({
      index,
      align: 'center',
      behavior: 'auto',
    });

    setHighlightedIndex(index);
    if (highlightTimeoutRef.current) {
      clearTimeout(highlightTimeoutRef.current);
    }
    highlightTimeoutRef.current = setTimeout(() => {
      setHighlightedIndex(null);
      highlightTimeoutRef.current = null;
    }, HIGHLIGHT_DURATION_MS);
  };

  return (
    <PanelGroup
      autoSaveId={'translation-list'}
      direction="horizontal"
      className="flex h-0 w-full grow flex-row"
    >
      <Panel
        className="@container flex h-full w-60 flex-col gap-2 overflow-y-auto p-2"
        minSize={16}
        defaultSize={16}
      >
        {uniqueEntries.length > 0 ? (
          <>
            <div className="text-muted-foreground flex h-10 flex-col gap-1 text-sm @min-[192px]:h-5 @min-[192px]:flex-row @min-[192px]:justify-between">
              <span className="">{uniqueEntries.length} words</span>
              <span className={!hoveredWord ? 'italic' : ''}>
                {hoveredWord
                  ? `${hoveredWord.simplified} (${hoveredWord.pinyin})`
                  : 'No word hovered'}
              </span>
            </div>
            <div className="grow overflow-x-clip overflow-y-auto">
              <div className="flex h-fit flex-row flex-wrap">
                {uniqueEntries.map((t, index) => (
                  <Button
                    key={`${t.simplified}-${index}`}
                    variant="outline"
                    className={cn(
                      'flex-1 px-2 py-1 text-lg font-normal',
                      activeWord === t.simplified
                        ? 'border-selected-border bg-selected text-selected-foreground hover:bg-selected/80'
                        : ''
                    )}
                    onClick={() => {
                      setActiveWord(t.simplified);
                      scrollToEntry(index);
                    }}
                    onMouseOver={() => setHoveredWord(t)}
                    onMouseOut={() => setHoveredWord(null)}
                    onFocus={() => setHoveredWord(t)}
                    onBlur={() => setHoveredWord(null)}
                  >
                    {t.simplified}
                  </Button>
                ))}
              </div>
            </div>
          </>
        ) : (
          <div className="flex h-full flex-col items-center justify-center gap-2">
            <MessageSquareWarning className="text-muted-foreground size-8" />
            <span className="text-muted-foreground w-[50%] text-center">
              No words found.
            </span>
          </div>
        )}
      </Panel>
      <PanelResizeHandle className="hover:border-e-foreground/20 flex h-full items-center border-e transition-colors" />
      <Panel
        className="flex h-full grow flex-col items-center justify-center gap-2 overflow-auto"
        minSize={25}
        defaultSize={40}
      >
        {uniqueEntries.length > 0 ? (
          <Virtuoso
            ref={virtuosoRef}
            className="h-full w-full"
            totalCount={uniqueEntries.length}
            itemContent={(index) => {
              const entry = uniqueEntries[index];

              return (
                <DictionaryEntryCard
                  className={cn('mx-2 pb-1', index === 0 && 'pt-2')}
                  entry={entry}
                  isSelected={selectedEntry === entry}
                  isHighlighted={index === highlightedIndex}
                  handleSelect={setSelectedEntry}
                />
              );
            }}
          />
        ) : (
          <>
            <MessageSquareMore className="text-muted-foreground size-8" />
            <span className="text-muted-foreground w-[50%] text-center">
              No dictionary entries to display.
            </span>
          </>
        )}
      </Panel>
      <PanelResizeHandle className="hover:border-e-foreground/20 flex h-full items-center border-e transition-colors" />
      <Panel minSize={25} defaultSize={44} collapsible>
        <ExternalTranslation entry={selectedEntry} />
      </Panel>
    </PanelGroup>
  );
}
