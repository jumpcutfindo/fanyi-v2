import { act, fireEvent, render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { DictionaryPage } from '@renderer/pages/DictionaryPage';
import { useDictionariesStore } from '@renderer/stores/useDictionariesStore';

const entryDialogModuleLoads = vi.fn();

vi.mock('@renderer/components/ui/Tooltip', () => ({
  Tooltip: ({ children }: { children?: ReactNode }) => <>{children}</>,
  TooltipTrigger: ({ children }: { children?: ReactNode }) => <>{children}</>,
  TooltipContent: () => null,
}));

vi.mock('@renderer/features/dictionary/components/DictionaryManager', () => ({
  DictionaryManager: () => null,
}));

vi.mock('@renderer/features/dictionary/components/DictionaryEntryList', () => ({
  DictionaryEntryList: () => null,
}));

vi.mock(
  '@renderer/features/dictionary/components/DictionaryFormDialog',
  () => ({
    DictionaryFormDialog: () => null,
  })
);

vi.mock(
  '@renderer/features/dictionary/queries/deleteDictionary.mutation',
  () => ({
    useDeleteDictionaryMutation: () => ({ mutate: vi.fn() }),
  })
);

vi.mock(
  '@renderer/features/dictionary/components/DictionaryEntryDialog',
  () => {
    entryDialogModuleLoads();
    return {
      DictionaryEntryDialog: () => <div>entry dialog loaded</div>,
    };
  }
);

describe('DictionaryPage', () => {
  beforeEach(() => {
    entryDialogModuleLoads.mockClear();
    useDictionariesStore.setState({
      selectedDictionary: {
        id: 'dictionary-1',
        name: 'Test dictionary',
        createdOn: new Date(),
        modifiedOn: new Date(),
        type: 'custom',
        wordCount: 1,
      },
    });
  });

  it('loads the entry dialog only after it is opened', async () => {
    const { container } = render(<DictionaryPage />);

    expect(entryDialogModuleLoads).not.toHaveBeenCalled();
    expect(screen.queryByText('entry dialog loaded')).not.toBeInTheDocument();

    const addButton = container
      .querySelector('.lucide-plus')
      ?.closest('button');
    expect(addButton).not.toBeNull();
    await act(async () => {
      fireEvent.click(addButton!);
    });

    expect(await screen.findByText('entry dialog loaded')).toBeInTheDocument();
    expect(entryDialogModuleLoads).toHaveBeenCalledTimes(1);
  });
});
