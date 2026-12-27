import { useMemo } from 'react'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { worldApi } from '../api/endpoints'
import { queryKeys } from '../api/queryKeys'
import {
  defaultProfilePreferences,
  parseProfilePreferencesState,
  type ProfilePreferences,
  type ProfilePreferencesPatch,
  type ProfilePreferencesState,
} from '../lib/bulkPresets'

function newPreferenceKey(): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return `pref-${crypto.randomUUID()}`
  }
  return `pref-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`
}

/** Server-backed per-profile bulk presets/basket templates query. */
export function useProfilePreferences(enabled = true) {
  return useQuery({
    queryKey: queryKeys.profilePreferences,
    queryFn: () => worldApi.preferences(),
    enabled,
    staleTime: 5_000,
  })
}

/** Parsed state with malformed payloads disabled instead of guessed. */
export function useProfilePreferencesState(enabled = true): {
  preferences: ProfilePreferences
  usable: boolean
  loading: boolean
  error: unknown
} {
  const query = useProfilePreferences(enabled)
  const parsed: ProfilePreferencesState = useMemo(
    () =>
      query.data
        ? parseProfilePreferencesState(query.data)
        : {
            usable: false,
            error: null,
            preferences: defaultProfilePreferences(),
          },
    [query.data],
  )
  return {
    preferences: parsed.preferences,
    usable: Boolean(query.isSuccess && parsed.usable),
    loading: query.isLoading,
    error: query.isError ? query.error : parsed.error ? new Error(parsed.error) : null,
  }
}

export interface UpdateProfilePreferencesVariables {
  patch: ProfilePreferencesPatch
  idempotencyKey?: string
}

/** Bounded idempotent profile preferences update. */
export function useUpdateProfilePreferences() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({ patch, idempotencyKey }: UpdateProfilePreferencesVariables) =>
      worldApi.updatePreferences(patch, idempotencyKey ?? newPreferenceKey()),
    onSuccess: (data) => {
      queryClient.setQueryData(queryKeys.profilePreferences, data)
    },
  })
}
