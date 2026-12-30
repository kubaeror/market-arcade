import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useNavigate } from 'react-router-dom'

import type {
  SavedScreen,
  ScreenerColumnId,
  ScreenerCondition,
  ScreenerConfig,
  ScreenerRow,
} from '../../lib/screener'
import {
  SCREENER_COLUMNS,
  computeScreenAlertsFromMatches,
  defaultScreenerConfig,
  screenMatchesFromResults,
  type AlertState,
} from '../../lib/screener'
import {
  SCREENER_MAX_CONDITIONS,
  SCREENER_MAX_CONDITION_VALUE_LENGTH,
  savedScreenValidationError,
  screenerConfigValidationError,
} from '../../lib/screenerRules'
import { useBasket } from '../../context/basket'
import { itemDisplayName } from '../../lib/skuDisplay'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { useMe } from '../../hooks/queries'
import { useScreenerData } from '../../hooks/screenerQueries'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import {
  readScreenerAlerts,
  readScreenerScreens,
  writeScreenerAlerts,
  writeScreenerScreens,
} from '../../lib/storage'
import { useToast } from '../../components/ui/ToastContext'
import { cloneConfig, newConditionId } from '../../components/screener/screenerHelpers'
import {
  mergeScreenAlerts,
  selectedMetaFromRow,
  validateSavedScreens,
  type SelectedRowMeta,
} from './screenerPageHelpers'

const PAGE_SIZE = 50
const EMPTY_ROWS: ScreenerRow[] = []

export { PAGE_SIZE }

export function useScreenerPage() {
  const me = useMe(true)
  const basket = useBasket()
  const navigate = useNavigate()
  const toast = useToast()

  const profileId = me.data?.id ?? ''
  const [config, setConfig] = useState<ScreenerConfig>(() => defaultScreenerConfig())
  const [screens, setScreens] = useState<SavedScreen[]>([])
  const [screensProfile, setScreensProfile] = useState<string | null>(null)
  const [screenName, setScreenName] = useState('')
  const [alertOnSave, setAlertOnSave] = useState(true)
  const [selectedBySku, setSelectedBySku] = useState<Record<string, SelectedRowMeta>>({})
  const [page, setPage] = useState(1)
  const [search, setSearch] = useState('')
  const [newScreenAlerts, setNewScreenAlerts] = useState<
    Array<{ screenId: string; screenName: string; newSkus: string[] }>
  >([])
  const [showColumns, setShowColumns] = useState(false)
  const alertStateRef = useRef<AlertState>({ seenByScreen: {} })
  const configValidationError = screenerConfigValidationError(config)
  const screenValidationErrors = useMemo(() => validateSavedScreens(screens), [screens])
  const validScreens = useMemo(
    () => screens.filter((screen) => !screenValidationErrors[screen.id]),
    [screens, screenValidationErrors],
  )
  const dataQuery = useScreenerData({
    config,
    search,
    page,
    screens: validScreens,
    perPage: PAGE_SIZE,
  })

  // Load profile-scoped saved screens + alert state.
  if (profileId && screensProfile !== profileId) {
    setScreensProfile(profileId)
    setScreens(readScreenerScreens<SavedScreen>(profileId))
    setNewScreenAlerts([])
    setSelectedBySku({})
    setPage(1)
  }
  useEffect(() => {
    if (!profileId) return
    const alerts = readScreenerAlerts<AlertState>(profileId, { seenByScreen: {} })
    alertStateRef.current =
      alerts && typeof alerts.seenByScreen === 'object' ? alerts : { seenByScreen: {} }
  }, [profileId])

  const persistScreens = useCallback(
    (next: SavedScreen[]) => {
      setScreens(next)
      if (profileId) {
        writeScreenerScreens(profileId, next)
      }
    },
    [profileId],
  )

  // Evaluate saved-screen alerts whenever the server summaries or screens change.
  useEffect(() => {
    const data = dataQuery.data
    if (
      !profileId ||
      screensProfile !== profileId ||
      !data ||
      dataQuery.isPlaceholderData ||
      dataQuery.isError
    ) {
      return
    }
    const matches = screenMatchesFromResults(data.screens)
    const result = computeScreenAlertsFromMatches(matches, screens, alertStateRef.current)
    alertStateRef.current = result.nextState
    writeScreenerAlerts(profileId, result.nextState)
    if (result.alerts.length > 0) {
      setNewScreenAlerts((current) => mergeScreenAlerts(current, result.alerts))
      toast.info(
        result.alerts
          .map((alert) => `${alert.screenName}: ${alert.newSkus.length} new match${alert.newSkus.length === 1 ? '' : 'es'}`)
          .join(' · '),
        'Screener alert',
      )
    }
  }, [
    dataQuery.data,
    dataQuery.isError,
    dataQuery.isPlaceholderData,
    screens,
    profileId,
    screensProfile,
    toast,
  ])

  const data = dataQuery.data
  const settledData = data
  if (settledData && settledData.total_pages > 0 && page > settledData.total_pages) {
    setPage(settledData.total_pages)
  }
  const totalPages = settledData?.total_pages ?? 1
  const currentPage = Math.min(page, totalPages)
  const currentData =
    settledData && settledData.page === page && page <= settledData.total_pages
      ? settledData
      : undefined
  const hasCurrentPageData = Boolean(currentData)
  const pageRows = currentData ? currentData.items : EMPTY_ROWS
  const filteredTotal = currentData ? currentData.total : 0
  const screenMatchCounts = useMemo(() => {
    const counts: Record<string, number> = {}
    for (const result of settledData?.screens ?? []) {
      counts[result.id] = result.total
    }
    return counts
  }, [settledData])

  useResetOnChange(`${config.logic}:${JSON.stringify(config.conditions)}:${search}`, () => {
    setPage(1)
  })

  const selectedSkus = useMemo(() => Object.keys(selectedBySku), [selectedBySku])
  const selectedSet = useMemo(() => new Set(selectedSkus), [selectedSkus])
  const pageRowsBySku = useMemo(
    () => new Map(pageRows.map((row) => [row.sku, row])),
    [pageRows],
  )
  const offPageSelectedSkus = useMemo(
    () => selectedSkus.filter((sku) => !pageRowsBySku.has(sku)),
    [selectedSkus, pageRowsBySku],
  )
  const lookupKey = settledData
    ? `${settledData.revision}:${settledData.world_time_ms}`
    : undefined
  const lookupBySku = useSkuLookup(offPageSelectedSkus, lookupKey, Boolean(settledData))
  const selectedRows = useMemo(
    () =>
      selectedSkus
        .map((sku) => {
          const pageRow = pageRowsBySku.get(sku)
          if (pageRow) {
            return selectedMetaFromRow(pageRow)
          }
          const lookup = lookupBySku.get(sku)
          if (lookup) {
            return selectedMetaFromRow({
              sku,
              name: lookup.name,
              image: lookup.image,
              rarity_color: lookup.rarity_color,
              price_cents: lookup.best_ask_cents ?? lookup.reference_price_cents,
              reference_price_cents: lookup.reference_price_cents,
            })
          }
          return selectedBySku[sku]
        })
        .filter((row): row is SelectedRowMeta => Boolean(row)),
    [selectedSkus, pageRowsBySku, lookupBySku, selectedBySku],
  )
  const activeColumns = useMemo(() => {
    const set = new Set(config.columns)
    return SCREENER_COLUMNS.filter((column) => set.has(column.id))
  }, [config.columns])

  const updateConfig = (updater: (current: ScreenerConfig) => ScreenerConfig) => {
    setConfig((current) => updater(cloneConfig(current)))
  }

  const addCondition = () => {
    if (config.conditions.length >= SCREENER_MAX_CONDITIONS) {
      toast.error(
        `At most ${SCREENER_MAX_CONDITIONS} conditions are allowed.`,
        'Conditions',
      )
      return
    }
    updateConfig((current) => ({
      ...current,
      conditions: [
        ...current.conditions,
        {
          id: newConditionId(),
          field: 'spread_bps',
          op: 'gte',
          value: '800',
        },
      ],
    }))
  }

  const updateCondition = (id: string, patch: Partial<ScreenerCondition>) => {
    const boundedPatch =
      patch.value !== undefined
        ? { ...patch, value: patch.value.slice(0, SCREENER_MAX_CONDITION_VALUE_LENGTH) }
        : patch
    updateConfig((current) => ({
      ...current,
      conditions: current.conditions.map((condition) =>
        condition.id === id ? { ...condition, ...boundedPatch } : condition,
      ),
    }))
  }

  const removeCondition = (id: string) => {
    updateConfig((current) => ({
      ...current,
      conditions: current.conditions.filter((condition) => condition.id !== id),
    }))
  }

  const toggleColumn = (columnId: ScreenerColumnId) => {
    updateConfig((current) => ({
      ...current,
      columns: current.columns.includes(columnId)
        ? current.columns.filter((entry) => entry !== columnId)
        : [...current.columns, columnId],
    }))
  }

  const saveScreen = () => {
    const name = screenName.trim()
    if (!name) {
      toast.error('Enter a name for this screen before saving.', 'Save screen')
      return
    }
    if (profileId && screensProfile !== profileId) {
      toast.error('Profile is still loading — try again.', 'Save screen')
      return
    }
    const validationError = screenerConfigValidationError(config)
    if (validationError) {
      toast.error(validationError, 'Save screen')
      return
    }
    const now = Date.now()
    const screen: SavedScreen = {
      id: `scr_${now.toString(36)}_${Math.random().toString(36).slice(2, 6)}`,
      name,
      config: cloneConfig(config),
      alertEnabled: alertOnSave,
      createdAt: now,
      updatedAt: now,
    }
    persistScreens([...screens, screen])
    setScreenName('')
    toast.success(
      `Saved screen “${name}”${screen.alertEnabled ? ' with new-match alerts enabled' : ''}.`,
      'Screen saved',
    )
  }

  const overwriteScreen = (id: string) => {
    const validationError = savedScreenValidationError({
      id,
      config: { logic: config.logic, conditions: config.conditions },
    })
    if (validationError) {
      toast.error(validationError, 'Update screen')
      return
    }
    persistScreens(
      screens.map((screen) =>
        screen.id === id
          ? { ...screen, config: cloneConfig(config), updatedAt: Date.now() }
          : screen,
      ),
    )
    toast.success('Saved screen updated with the current conditions and columns.', 'Screen updated')
  }

  const loadScreen = (screen: SavedScreen) => {
    const validationError = savedScreenValidationError(screen)
    if (validationError) {
      toast.error(validationError, 'Load screen')
      return
    }
    setConfig(cloneConfig(screen.config))
    toast.info(`Loaded saved screen “${screen.name}”.`, 'Screen loaded')
  }

  const toggleAlert = (id: string) => {
    const next = screens.map((screen) =>
      screen.id === id
        ? { ...screen, alertEnabled: !screen.alertEnabled, updatedAt: Date.now() }
        : screen,
    )
    persistScreens(next)
  }

  const deleteScreen = (screen: SavedScreen) => {
    persistScreens(screens.filter((entry) => entry.id !== screen.id))
    toast.info(`Deleted saved screen “${screen.name}”.`, 'Screen deleted')
  }

  const toggleRow = (row: ScreenerRow) => {
    setSelectedBySku((current) => {
      const next = { ...current }
      if (next[row.sku]) {
        delete next[row.sku]
      } else {
        next[row.sku] = selectedMetaFromRow(row)
      }
      return next
    })
  }

  const pageAllSelected =
    pageRows.length > 0 && pageRows.every((row) => selectedSet.has(row.sku))
  const togglePage = () => {
    setSelectedBySku((current) => {
      const next = { ...current }
      if (pageAllSelected) {
        for (const row of pageRows) {
          delete next[row.sku]
        }
      } else {
        for (const row of pageRows) {
          next[row.sku] = selectedMetaFromRow(row)
        }
      }
      return next
    })
  }

  const addSelectedToBasket = () => {
    if (selectedRows.length === 0) return
    const remaining = Math.max(0, 10 - basket.count)
    const toAdd = selectedRows.slice(0, remaining)
    for (const row of toAdd) {
      basket.addItem(
        {
          sku: row.sku,
          name: row.name,
          image: row.image,
          rarityColor: row.rarity_color,
        },
        {
          kind: 'limit',
          side: 'buy',
          sku: row.sku,
          price_cents: row.price_cents ?? row.reference_price_cents,
          qty: 1,
        },
      )
    }
    if (toAdd.length < selectedRows.length) {
      toast.info(
        `Added ${toAdd.length} legs — basket limit is 10 (existing ${basket.count}, ${selectedRows.length - toAdd.length} skipped).`,
        'Basket limit',
      )
    } else {
      toast.success(
        `Added ${toAdd.length} selected SKU${toAdd.length === 1 ? '' : 's'} as limit buy legs to the basket.`,
        'Added to basket',
      )
    }
    setSelectedBySku({})
  }

  const createLadderFromSelection = () => {
    if (selectedRows.length === 0) return
    const first = selectedRows[0]
    navigate(
      `/market/${encodeURIComponent(first.sku)}?ticket=ladder&side=buy&from=screener`,
    )
    const firstName = itemDisplayName({ name: first.name, sku: first.sku })
    toast.info(
      selectedRows.length > 1
        ? `Opening the ladder ticket for ${firstName}. Configure steps and distribution in the Market ticket; repeat for other selected rows.`
        : `Opening the ladder ticket for ${firstName}.`,
      'Create ladder',
    )
  }

  const resetConfig = () => {
    setConfig(defaultScreenerConfig())
  }

  return {
    me,
    basket,
    settledData,
    dataQuery,
    filteredTotal,
    config,
    updateConfig,
    addCondition,
    updateCondition,
    removeCondition,
    resetConfig,
    configValidationError,
    showColumns,
    setShowColumns,
    toggleColumn,
    screens,
    screenName,
    setScreenName,
    alertOnSave,
    setAlertOnSave,
    saveScreen,
    screenMatchCounts,
    screenValidationErrors,
    overwriteScreen,
    loadScreen,
    toggleAlert,
    deleteScreen,
    newScreenAlerts,
    setNewScreenAlerts,
    search,
    setSearch,
    currentPage,
    totalPages,
    pageRows,
    activeColumns,
    selectedSkus,
    selectedSet,
    pageAllSelected,
    hasCurrentPageData,
    addSelectedToBasket,
    createLadderFromSelection,
    setSelectedBySku,
    toggleRow,
    togglePage,
    setPage,
  }
}

export type ScreenerPageModel = ReturnType<typeof useScreenerPage>
