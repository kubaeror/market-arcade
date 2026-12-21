import { createContext, useContext } from 'react'

export type ConnectionState = 'connecting' | 'connected' | 'reconnecting' | 'polling'

export interface EventStreamState {
  connection: ConnectionState
  lastEventAt: number | null
  lastRevision: number | null
}

export const EventStreamContext = createContext<EventStreamState>({
  connection: 'connecting',
  lastEventAt: null,
  lastRevision: null,
})

export function useEventStreamState(): EventStreamState {
  return useContext(EventStreamContext)
}
