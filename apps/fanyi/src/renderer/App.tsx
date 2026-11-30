import { Navbar } from '@renderer/components/Navbar';
import { Titlebar } from '@renderer/components/Titlebar';
import { DictionaryPage } from '@renderer/pages/DictionaryPage';
import { ScreenshotPage } from '@renderer/pages/ScreenshotPage';
import { useNavbarStore } from '@renderer/stores/useNavbarStore';

function App() {
  const { navbarState } = useNavbarStore();

  const renderApp = () => {
    switch (navbarState) {
      case 'screenshot':
        return <ScreenshotPage />;
      case 'dictionaries':
        return <DictionaryPage />;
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
