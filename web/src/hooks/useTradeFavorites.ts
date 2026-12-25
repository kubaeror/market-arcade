import { useMemo } from 'react'

import { errorMessage } from '../api/client'
import { useToast } from '../components/ui/ToastContext'
import { useToggleTradeFavorite, useTradeFavorites } from './venueQueries'

/** Favorite SKUs for a profile plus the shared toggle mutation/toasts. */
export function useTradeFavoritesController(profileId: string) {
  const toast = useToast()
  const favoritesQuery = useTradeFavorites(profileId)
  const favoriteSet = useMemo(
    () => new Set(favoritesQuery.data?.items ?? []),
    [favoritesQuery.data?.items],
  )
  const toggleFavorite = useToggleTradeFavorite(profileId)
  const handleToggleFavorite = (sku: string) => {
    const nextFavorite = !favoriteSet.has(sku)
    toggleFavorite.mutate(
      { sku, favorite: nextFavorite },
      {
        onSuccess: () => {
          toast.success(
            nextFavorite ? 'Added to Trade favorites.' : 'Removed from Trade favorites.',
            'Favorites',
          )
        },
        onError: (error) => toast.error(errorMessage(error), 'Favorites update failed'),
      },
    )
  }
  return { favoriteSet, handleToggleFavorite }
}
