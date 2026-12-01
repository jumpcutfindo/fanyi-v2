import { Loader2 } from 'lucide-react';
import { lazy, Suspense } from 'react';

import { Navbar } from '@renderer/components/Navbar';
import { Titlebar } from '@renderer/components/Titlebar';
import { ScreenshotPage } from '@renderer/pages/ScreenshotPage';
import { useNavbarStore } from '@renderer/stores/useNavbarStore';

const DictionaryPage = lazy(() =>
  import('@renderer/pages/DictionaryPage').then((module) => ({
    default: module.DictionaryPage,
  }))
);

function App() {
  const { navbarState } = useNavbarStore();

  const renderApp = () => {
    switch (navbarState) {
      case 'screenshot':
        return <ScreenshotPage />;
      case 'dictionaries':
        return (
          <Suspense
            fallback={
              <div className="flex w-full items-center justify-center">
                <Loader2 className="animate-spin" />
              </div>
            }
          >
            <DictionaryPage />
          </Suspense>
        );
    }
  };

  return (
    <div className="flex h-full flex-col">
      <Titlebar />
      <div className="flex h-0 grow flex-row">
        <Navbar />
        {renderApp()}
      </div>
    </div>
  );
}

export default App;
