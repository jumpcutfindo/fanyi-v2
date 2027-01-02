import { Loader2Icon } from 'lucide-react';
import { useRef, useState } from 'react';
import {
  ImperativePanelHandle,
  Panel,
  PanelGroup,
  PanelResizeHandle,
} from 'react-resizable-panels';
import { TranslationImage } from './TranslationImage';

import { Button } from '@renderer/components/ui/Button';
import { TranslationList } from '@renderer/features/translation/components/TranslationList';
import { useGetOcrWithScreenshotQuery } from '@renderer/features/translation/queries/getOcrWithScreenshot.query';
import { cn } from '@renderer/lib/utils';
import { TranslationTab } from '@renderer/stores/useTabStore';

interface TranslationTabContentProps {
  tab: TranslationTab;
}

export function TranslationTabContent({ tab }: TranslationTabContentProps) {
  const { id, screenshotUrl, screenshotBuffer } = tab;

  const translationListRef = useRef<ImperativePanelHandle>(null);

  const [isImageExpanded, setIsImageExpanded] = useState(false);

  // `screenshotBuffer` is created once when the tab is added, so the OCR call
  // reuses the same bytes across renders instead of decoding a data URI.
  const {
    data: ocrResponse,
    isPending: isOcrTextPending,
    isError: isOcrError,
    refetch: refetchOcr,
  } = useGetOcrWithScreenshotQuery(id, screenshotBuffer);

  return (
    <div className="bg-background flex h-full w-full flex-col items-center justify-center">
      {isOcrTextPending ? (
        <div className="flex flex-col items-center gap-8">
          <img
            src={screenshotUrl}
            loading="lazy"
            decoding="async"
            className={cn(
              'bg-image-backdrop max-h-120 w-full object-scale-down lg:max-h-180'
            )}
          />
          <Loader2Icon className="animate-spin" />
          <span>Reading and translating image...</span>
        </div>
      ) : isOcrError || !ocrResponse ? (
        <div className="flex flex-col items-center gap-4 p-8 text-center">
          <img
            src={screenshotUrl}
            loading="lazy"
            decoding="async"
            className={cn(
              'bg-image-backdrop max-h-120 w-full object-scale-down lg:max-h-180'
            )}
          />
          <span className="text-destructive">Failed to read the image.</span>
          <Button
            variant="secondary"
            type="button"
            onClick={() => refetchOcr()}
          >
            Retry OCR
          </Button>
        </div>
      ) : (
        <PanelGroup
          autoSaveId="translation-tab"
          direction="vertical"
          className="flex h-full w-full flex-col"
        >
          <Panel defaultValue={25}>
            <TranslationImage
              ocrResult={ocrResponse.ocrResult}
              screenshotUrl={screenshotUrl}
              screenshotBuffer={screenshotBuffer}
              isExpanded={isImageExpanded}
              toggleExpanded={() => {
                if (!translationListRef.current) {
                  return;
                }

                if (translationListRef.current.isExpanded()) {
                  setIsImageExpanded(true);
                  translationListRef.current.collapse();
                } else {
                  translationListRef.current.expand();
                  setIsImageExpanded(false);
                }
              }}
            />
          </Panel>
          <PanelResizeHandle className="hover:border-t-foreground/20 flex w-full items-center border-t transition-colors" />
          <Panel
            ref={translationListRef}
            defaultValue={75}
            minSize={50}
            collapsible
          >
            <TranslationList
              ocrResult={ocrResponse.ocrResult}
              translations={ocrResponse.translations}
            />
          </Panel>
        </PanelGroup>
      )}
    </div>
  );
}
