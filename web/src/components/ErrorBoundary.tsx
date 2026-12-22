import { Component, type ErrorInfo, type ReactNode } from 'react'
import { RefreshCw } from 'lucide-react'

import { reportClientError } from '../lib/clientErrors'
import { Button } from './ui/Button'

interface Props {
  children: ReactNode
}

interface State {
  hasError: boolean
  message: string
}

const CHUNK_LOAD_ERROR_PATTERN =
  /dynamically imported module|importing a module script failed|error loading dynamically imported module|chunkloaderror|loading chunk \d+ failed/i

/** Top-level error boundary: renders a branded recovery card instead of a blank screen. */
export class ErrorBoundary extends Component<Props, State> {
  state: State = { hasError: false, message: '' }

  static getDerivedStateFromError(error: unknown): State {
    const raw = error instanceof Error ? error.message : ''
    const message =
      raw && CHUNK_LOAD_ERROR_PATTERN.test(raw)
        ? 'A page failed to load. Check your connection and reload.'
        : raw || 'An unexpected client error occurred.'
    return { hasError: true, message }
  }

  componentDidCatch(error: unknown, info: ErrorInfo): void {
    // Sanitized, opt-out client error report (see lib/clientErrors).
    void reportClientError(error, info.componentStack)
  }

  render() {
    if (!this.state.hasError) {
      return this.props.children
    }
    return (
      <div className="flex min-h-screen items-center justify-center p-6">
        <div className="card-surface w-full max-w-md p-8 text-center">
          <img src="/vault-mark.svg" alt="" className="mx-auto size-12" />
          <p className="micro-label mt-4 text-lavender">VAULT730</p>
          <h1 className="mt-2 font-display text-xl font-bold">Something broke in the storefront</h1>
          <p className="mt-2 text-sm text-text2">
            {this.state.message || 'The interface hit an unexpected error.'}
          </p>
          <Button
            className="mt-6"
            variant="primary"
            leftIcon={<RefreshCw className="size-4" />}
            onClick={() => window.location.reload()}
          >
            Reload application
          </Button>
        </div>
      </div>
    )
  }
}
