import { Plus } from 'lucide-react';
import { useState } from 'react';

import { DictionaryMinimal } from '@shared/types/dictionary';
import { SidebarContent, SidebarHeader } from '@renderer/components/Sidebar';
import { Button } from '@renderer/components/ui/Button';
import { DictionaryFormDialog } from '@renderer/features/dictionary/components/DictionaryFormDialog';
import { useGetDictionaries } from '@renderer/features/dictionary/queries/getDictionaries.query';
import { cn } from '@renderer/lib/utils';
import { useDictionariesStore } from '@renderer/stores/useDictionariesStore';

export function DictionaryManager() {
  const { selectedDictionary, setSelectedDictionary } = useDictionariesStore();

  const { data: dictionaries } = useGetDictionaries();

  const [dictionaryDialogOpen, setDictionaryDialogOpen] = useState(false);

  return (
    <>
      <SidebarHeader title="Dictionaries">
        <Button
          variant="ghost"
          type="button"
          size="icon"
          onClick={() => setDictionaryDialogOpen(true)}
        >
          <Plus />
        </Button>
      </SidebarHeader>
      <SidebarContent>
        {dictionaries?.map((dictionary) => (
          <DictionaryItem
            key={dictionary.name}
            dictionary={dictionary}
            handleSelect={() => {
              if (selectedDictionary?.id === dictionary.id) {
                setSelectedDictionary(null);
                return;
              }

              setSelectedDictionary(dictionary);
            }}
          />
        ))}
      </SidebarContent>
      <DictionaryFormDialog
        open={dictionaryDialogOpen}
        setOpen={setDictionaryDialogOpen}
        mode="create"
      />
    </>
  );
}

interface DictionaryItemProps {
  dictionary: DictionaryMinimal;
  handleSelect: () => void;
}

function DictionaryItem({ dictionary, handleSelect }: DictionaryItemProps) {
  const { selectedDictionary } = useDictionariesStore();

  return (
    <div className="relative text-sm">
      <button
        type="button"
        className={cn(
          'focus-visible:ring-ring flex w-full flex-col gap-2 rounded-md border p-2.5 text-start transition-colors hover:cursor-pointer focus-visible:ring-2 focus-visible:outline-none',
          selectedDictionary?.id === dictionary.id
            ? 'border-selected-border bg-selected text-selected-foreground hover:bg-selected/80'
            : 'bg-card hover:bg-accent/60'
        )}
        onClick={handleSelect}
      >
        <span>{dictionary.name}</span>
        <span className="text-muted-foreground text-xs">
          {dictionary.wordCount} words
        </span>
      </button>
    </div>
  );
}
