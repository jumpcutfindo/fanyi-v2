import { keybindDisplayTokens } from '@renderer/utils/keybind.util';

interface PresetKeybindDisplayProps {
  keybind?: string;
}

export function PresetKeybindDisplay({ keybind }: PresetKeybindDisplayProps) {
  if (!keybind) return null;

  const keys = keybindDisplayTokens(keybind);

  return (
    <span className="flex flex-row gap-1">
      {keys.map((k) => (
        <span
          key={`${k}`}
          className="border-border bg-card text-muted-foreground rounded-md border px-1.5 py-0.5 text-xs shadow-xs"
        >
          {k}
        </span>
      ))}
    </span>
  );
}
