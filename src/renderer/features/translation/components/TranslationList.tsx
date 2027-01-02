import { MessageSquareMore, MessageSquareWarning } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Panel, PanelGroup, PanelResizeHandle } from 'react-resizable-panels';
import { Virtuoso, VirtuosoHandle } from 'react-virtuoso';

import { DictionaryEntry } from '@shared/types/dictionary';
import { OcrResult } from '@shared/types/ocr';
import { DictionaryEntryCard } from '@renderer/components/DictionaryEntryCard';
import { Button } from '@renderer/components/ui/Button';
import { WordDetailsPanel } from '@renderer/features/translation/components/WordDetailsPanel';
import { cn } from '@renderer/lib/utils';

const HIGHLIGHT_DURATION_MS = 1500;
const DETAILS_PANEL_ANIMATION_MS = 200;

interface TranslationListProps {
  ocrResult: OcrResult;
  translations: DictionaryEntry[];
}

export function TranslationList({ translations }: TranslationListProps) {
  const virtuosoRef = useRef<VirtuosoHandle>(null);
  const highlightTimeoutRef = useRef<ReturnType<typeof setTimeout> | null>(
    null
  );
  const closeTimeoutRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const uniqueEntries = useMemo(
    () => [...new Set(translations)],
    [translations]
  );

  const [activeWord, setActiveWord] = useState<string | null>(null);
  const [hoveredWord, setHoveredWord] = useState<DictionaryEntry | null>(null);
  const [selectedEntry, setSelectedEntry] = useState<DictionaryEntry | null>(
    null
  );
  const [isDetailsClosing, setIsDetailsClosing] = useState(false);
  const [highlightedIndex, setHighlightedIndex] = useState<number | null>(null);

  const openDetails = useCallback((entry: DictionaryEntry) => {
    if (closeTimeoutRef.current) {
      clearTimeout(closeTimeoutRef.current);
      closeTimeoutRef.current = null;
    }
    setIsDetailsClosing(false);
    setSelectedEntry(entry);
  }, []);

  const closeDetails = useCallback(() => {
    if (closeTimeoutRef.current) {
      return;
    }
    setIsDetailsClosing(true);
    closeTimeoutRef.current = setTimeout(() => {
      closeTimeoutRef.current = null;
      setSelectedEntry(null);
      setIsDetailsClosing(false);
    }, DETAILS_PANEL_ANIMATION_MS);
  }, []);

  useEffect(() => {
    return () => {
      if (highlightTimeoutRef.current) {
        clearTimeout(highlightTimeoutRef.current);
      }
      if (closeTimeoutRef.current) {
        clearTimeout(closeTimeoutRef.current);
      }
    };
  }, []);

  useEffect(() => {
    if (!selectedEntry) {
      return;
    }
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        closeDetails();
      }
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [selectedEntry, closeDetails]);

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
        id="translation-words"
        order={1}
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
                        ? 'border-primary dark:border-primary'
                        : ''
                    )}
                    onClick={() => {
                      setActiveWord(t.simplified);
                      openDetails(t);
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
      <PanelResizeHandle className="flex h-full items-center border-e hover:border-e-black/20" />
      <Panel
        id="translation-entries"
        order={2}
        className="flex h-full grow flex-col items-center justify-center gap-2 overflow-auto"
        minSize={25}
        defaultSize={selectedEntry ? 40 : 84}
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
                  handleSelect={openDetails}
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
      {selectedEntry ? (
        <>
          <PanelResizeHandle className="flex h-full items-center border-e hover:border-e-black/20" />
          <Panel
            id="translation-details"
            order={3}
            className="h-full min-w-0 overflow-hidden"
            minSize={25}
            defaultSize={44}
          >
            <div
              className={cn(
                'h-full w-full',
                isDetailsClosing
                  ? 'animate-out slide-out-to-right fill-mode-forwards duration-200'
                  : 'animate-in slide-in-from-right duration-200'
              )}
            >
              <WordDetailsPanel entry={selectedEntry} onClose={closeDetails} />
            </div>
          </Panel>
        </>
      ) : null}
    </PanelGroup>
  );
}
