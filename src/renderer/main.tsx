import '@fontsource-variable/inter';
import './index.css';

import { QueryClientProvider } from '@tanstack/react-query';
import React from 'react';
import ReactDOM from 'react-dom/client';
import { Toaster } from 'sonner';

import App from '@renderer/App';
import { installTauriApi } from '@renderer/lib/tauri-api';
import { queryClient } from '@renderer/query';

installTauriApi();

ReactDOM.createRoot(document.getElementById('root')!).render(
  <React.StrictMode>
    <QueryClientProvider client={queryClient}>
      <App />
      <Toaster richColors />
    </QueryClientProvider>
  </React.StrictMode>
);
