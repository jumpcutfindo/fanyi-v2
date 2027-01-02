import { BookOpen, Camera, Moon, Sun } from 'lucide-react';

import { Button } from '@renderer/components/ui/Button';
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from '@renderer/components/ui/Tooltip';
import { SettingsDialog } from '@renderer/features/preferences/components/SettingsDialog';
import { useDarkMode } from '@renderer/hooks/useDarkMode.hook';
import { cn } from '@renderer/lib/utils';
import { useNavbarStore } from '@renderer/stores/useNavbarStore';

const buttonClassName = 'size-8 rounded-lg p-2';

const activeButtonClassName =
  'bg-selected text-selected-foreground hover:bg-selected hover:text-selected-foreground shadow-xs';

export function Navbar() {
  const { navbarState, setNavbarState } = useNavbarStore();

  const { isDarkMode, toggleDarkMode } = useDarkMode();

  const getButtonClassName = (isActive: boolean) =>
    cn(
      buttonClassName,
      isActive
        ? activeButtonClassName
        : 'text-sidebar-foreground/70 hover:text-sidebar-foreground'
    );

  return (
    <nav
      aria-label="Primary"
      className="bg-sidebar border-sidebar-border flex h-full flex-col gap-1.5 border-r p-2"
    >
      <Tooltip>
        <TooltipTrigger asChild>
          <Button
            variant="ghost"
            className={getButtonClassName(navbarState === 'screenshot')}
            aria-label="Screenshot"
            aria-current={navbarState === 'screenshot' ? 'page' : undefined}
            onClick={() => setNavbarState('screenshot')}
          >
            <Camera />
          </Button>
        </TooltipTrigger>
        <TooltipContent side="right">Screenshot</TooltipContent>
      </Tooltip>
      <Tooltip>
        <TooltipTrigger asChild>
          <Button
            variant="ghost"
            className={getButtonClassName(navbarState === 'dictionaries')}
            aria-label="Dictionaries"
            aria-current={navbarState === 'dictionaries' ? 'page' : undefined}
            onClick={() => setNavbarState('dictionaries')}
          >
            <BookOpen />
          </Button>
        </TooltipTrigger>
        <TooltipContent side="right">Dictionaries</TooltipContent>
      </Tooltip>

      <div className="mt-auto flex flex-col justify-center gap-1.5">
        <Tooltip>
          <TooltipTrigger asChild>
            <Button
              variant="ghost"
              className={cn(
                buttonClassName,
                'text-sidebar-foreground/70 hover:text-sidebar-foreground'
              )}
              aria-label={
                isDarkMode ? 'Switch to light mode' : 'Switch to dark mode'
              }
              onClick={() => toggleDarkMode()}
            >
              {isDarkMode ? (
                <Moon className="size-3.5 fill-current" />
              ) : (
                <Sun className="size-3.5 fill-current" />
              )}
            </Button>
          </TooltipTrigger>
          <TooltipContent side="right">Toggle theme</TooltipContent>
        </Tooltip>
        <Tooltip>
          <TooltipTrigger asChild>
            <SettingsDialog />
          </TooltipTrigger>
          <TooltipContent side="right">Settings</TooltipContent>
        </Tooltip>
      </div>
    </nav>
  );
}
