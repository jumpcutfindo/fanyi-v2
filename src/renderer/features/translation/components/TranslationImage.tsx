import { Buffer } from 'buffer';
import { Files, ImageDown, Images, ImageUpscale } from 'lucide-react';
import { toast } from 'sonner';

import { OcrResult } from '@shared/types/ocr';
import { Button } from '@renderer/components/ui/Button';
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from '@renderer/components/ui/Tooltip';
import { bufferToBlob } from '@renderer/utils/image.util';

interface TranslationImageProps {
  ocrResult: OcrResult;
  screenshotUrl: string;
  screenshotBuffer: Buffer;
  isExpanded: boolean;
  toggleExpanded: () => void;
}

export function TranslationImage({
  ocrResult,
  screenshotUrl,
  screenshotBuffer,
  isExpanded,
  toggleExpanded,
}: TranslationImageProps) {
  // Directly call the function in the JSX
  const handleCopyText = () => {
    navigator.clipboard
      .writeText(ocrResult.results.map((r) => r.text).join(''))
      .then(() => {
        toast.success('Text copied to clipboard');
      });
  };

  const handleCopyImage = () => {
    const clipboardItem = new ClipboardItem({
      'image/png': bufferToBlob(screenshotBuffer),
    });

    navigator.clipboard.write([clipboardItem]).then(() => {
      toast.success('Image copied to clipboard');
    });
  };

  return (
    <div className="bg-image-backdrop flex h-full w-full flex-col items-center justify-center">
      <div className="flex h-0 grow">
        <img
          src={screenshotUrl}
          loading="lazy"
          decoding="async"
          className="max-h-full max-w-full object-scale-down"
        />
      </div>
      <div className="flex flex-row items-center gap-2 p-2">
        <Tooltip>
          <TooltipTrigger asChild>
            <Button variant="secondary" onClick={handleCopyImage} type="button">
              <Images />
            </Button>
          </TooltipTrigger>
          <TooltipContent side="bottom">Copy image</TooltipContent>
        </Tooltip>
        <Tooltip>
          <TooltipTrigger asChild>
            <Button variant="secondary" onClick={handleCopyText} type="button">
              <Files />
            </Button>
          </TooltipTrigger>
          <TooltipContent side="bottom">Copy read text</TooltipContent>
        </Tooltip>
        <Tooltip>
          <TooltipTrigger asChild>
            <Button variant="secondary" onClick={toggleExpanded} type="button">
              {isExpanded ? <ImageDown /> : <ImageUpscale />}
            </Button>
          </TooltipTrigger>
          <TooltipContent side="bottom">
            {isExpanded ? 'Shrink image' : 'Expand image'}
          </TooltipContent>
        </Tooltip>
      </div>
    </div>
  );
}
