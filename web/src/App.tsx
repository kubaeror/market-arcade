import { type ReactNode, useState } from 'react'
import { BrowserRouter } from 'react-router-dom'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'

import { ErrorBoundary } from './components/ErrorBoundary'
import { LiveEventsProvider } from './components/layout/LiveEventsProvider'
import { ToastProvider } from './components/ui/ToastProvider'
import { AppRoutes } from './routes'

function createQueryClient() {
  return new QueryClient({
    defaultOptions: {
      queries: {
        retry: (failureCount, error) => {
          if (error instanceof Error && 'status' in error) {
            const status = (error as { status?: number }).status
            if (status && status >= 400 && status < 500) {
              return false
            }
          }
          return failureCount < 2
        },
        refetchOnWindowFocus: false,
        staleTime: 1_000,
      },
      mutations: {
        retry: false,
      },
    },
  })
}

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
