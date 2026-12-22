import { type ReactNode, useState } from 'react'
import { BrowserRouter } from 'react-router-dom'
import { QueryClientProvider } from '@tanstack/react-query'

import { createQueryClient } from './api/queryConfig'
import { ErrorBoundary } from './components/ErrorBoundary'
import { LiveEventsProvider } from './components/layout/LiveEventsProvider'
import { ToastProvider } from './components/ui/ToastProvider'
import { AppRoutes } from './routes'

export function AppProviders({ children }: { children: ReactNode }) {
  const [queryClient] = useState(createQueryClient)
  return (
    <QueryClientProvider client={queryClient}>
      <ErrorBoundary>
        <ToastProvider>
          <LiveEventsProvider>{children}</LiveEventsProvider>
        </ToastProvider>
      </ErrorBoundary>
    </QueryClientProvider>
  )
}

function App() {
  return (
    <BrowserRouter>
      <AppProviders>
        <AppRoutes />
      </AppProviders>
    </BrowserRouter>
  )
}

export default App
