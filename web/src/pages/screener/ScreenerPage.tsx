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
  type AlertState,
} from '../../lib/screener'
import { useBasket } from '../../context/basket'
import { itemDisplayName } from '../../lib/skuDisplay'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { useMe } from '../../hooks/queries'
import { useScreenerData } from '../../hooks/screenerQueries'
import {
  readScreenerAlerts,
  readScreenerScreens,
  writeScreenerAlerts,
  writeScreenerScreens,
} from '../../lib/storage'
import { useToast } from '../../components/ui/ToastContext'
import { ScreenerColumnsPanel } from '../../components/screener/ScreenerColumnsPanel'
import { ScreenerHero } from '../../components/screener/ScreenerHero'
import { ScreenerConditionsPanel } from '../../components/screener/ScreenerConditionsPanel'
import { ScreenerResults } from '../../components/screener/ScreenerResults'
import { ScreenerSavedScreensPanel } from '../../components/screener/ScreenerSavedScreensPanel'
import { cloneConfig, newConditionId } from '../../components/screener/screenerHelpers'

const PAGE_SIZE = 50

export function ScreenerPage() {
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
  const [selectedBySku, setSelectedBySku] = useState<Record<string, ScreenerRow>>({})
  const [page, setPage] = useState(1)
  const [search, setSearch] = useState('')
  const [newScreenAlerts, setNewScreenAlerts] = useState<
    Array<{ screenId: string; screenName: string; newSkus: string[] }>
  >([])
  const [showColumns, setShowColumns] = useState(false)
  const alertStateRef = useRef<AlertState>({ seenByScreen: {} })
  const dataQuery = useScreenerData({ config, search, page, screens, perPage: PAGE_SIZE })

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
    if (!profileId || screensProfile !== profileId || !data) {
      return
    }
    const matches: Record<string, string[] | undefined> = {}
    for (const result of data.screens) {
      matches[result.id] = result.skus ?? []
    }
    const result = computeScreenAlertsFromMatches(matches, screens, alertStateRef.current)
    alertStateRef.current = result.nextState
    writeScreenerAlerts(profileId, result.nextState)
    if (result.alerts.length > 0) {
      setNewScreenAlerts((current) => {
        const merged = [...current]
        for (const alert of result.alerts) {
          const existing = merged.find((entry) => entry.screenId === alert.screenId)
          if (existing) {
            existing.newSkus = [...new Set([...existing.newSkus, ...alert.newSkus])]
          } else {
            merged.push(alert)
          }
        }
        return merged
      })
      toast.info(
        result.alerts
          .map((alert) => `${alert.screenName}: ${alert.newSkus.length} new match${alert.newSkus.length === 1 ? '' : 'es'}`)
          .join(' · '),
        'Screener alert',
      )
    }
  }, [dataQuery.data, screens, profileId, screensProfile, toast])

  const data = dataQuery.data
  const filteredTotal = data?.total ?? 0
  const totalPages = data?.total_pages ?? 1
  const currentPage = Math.min(page, totalPages)
  const pageRows = data?.items ?? []
  const screenMatchCounts = useMemo(() => {
    const counts: Record<string, number> = {}
    for (const result of dataQuery.data?.screens ?? []) {
      counts[result.id] = result.total
    }
    return counts
  }, [dataQuery.data])

  useResetOnChange(`${config.logic}:${JSON.stringify(config.conditions)}:${search}`, () => {
    setPage(1)
  })

  const selectedSkus = useMemo(() => Object.keys(selectedBySku), [selectedBySku])
  const selectedRows = useMemo(() => Object.values(selectedBySku), [selectedBySku])
  const selectedSet = useMemo(() => new Set(selectedSkus), [selectedSkus])
  const activeColumns = useMemo(() => {
    const set = new Set(config.columns)
    return SCREENER_COLUMNS.filter((column) => set.has(column.id))
  }, [config.columns])

  const updateConfig = (updater: (current: ScreenerConfig) => ScreenerConfig) => {
    setConfig((current) => updater(cloneConfig(current)))
  }

  const addCondition = () => {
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
    updateConfig((current) => ({
      ...current,
      conditions: current.conditions.map((condition) =>
        condition.id === id ? { ...condition, ...patch } : condition,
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
        next[row.sku] = row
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
          next[row.sku] = row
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

  if (me.isLoading && !me.data) {
    return (
      <div className="mx-auto max-w-[1520px] px-4 py-5 lg:px-6">
        <div className="panel-surface h-32 animate-pulse" />
      </div>
    )
  }

  const marketCount = data?.market_count ?? 0
  const consensusCount = data?.consensus_count ?? 0
  const fetchedAt = data?.world_time_ms ?? 0

  return (
    <div className="mx-auto max-w-[1520px] space-y-4 overflow-x-clip px-4 py-4 lg:px-6 lg:py-5">
      <ScreenerHero
        marketCount={marketCount}
        consensusCount={consensusCount}
        fetchedAt={fetchedAt}
        isFetching={dataQuery.isFetching}
        onRefresh={() => void dataQuery.refetch()}
      />

      <div className="grid grid-cols-1 gap-4 xl:grid-cols-[360px_minmax(0,1fr)] xl:items-start">
        <div className="min-w-0 space-y-4">
          <ScreenerConditionsPanel
            config={config}
            filteredCount={filteredTotal}
            rowsCount={data?.market_count ?? 0}
            updateConfig={updateConfig}
            addCondition={addCondition}
            updateCondition={updateCondition}
            removeCondition={removeCondition}
            resetConfig={resetConfig}
          />

          <ScreenerColumnsPanel
            config={config}
            showColumns={showColumns}
            setShowColumns={setShowColumns}
            toggleColumn={toggleColumn}
          />

          <ScreenerSavedScreensPanel
            screens={screens}
            screenName={screenName}
            setScreenName={setScreenName}
            alertOnSave={alertOnSave}
            setAlertOnSave={setAlertOnSave}
            saveScreen={saveScreen}
            screenMatchCounts={screenMatchCounts}
            overwriteScreen={overwriteScreen}
            loadScreen={loadScreen}
            toggleAlert={toggleAlert}
            deleteScreen={deleteScreen}
            config={config}
          />
        </div>

        <ScreenerResults
          newScreenAlerts={newScreenAlerts}
          onDismissAlert={(screenId) =>
            setNewScreenAlerts((current) => current.filter((entry) => entry.screenId !== screenId))
          }
          onSelectAlertSku={setSearch}
          totalMatches={filteredTotal}
          rowsCount={data?.market_count ?? 0}
          currentPage={currentPage}
          totalPages={totalPages}
          pageSize={PAGE_SIZE}
          pageRows={pageRows}
          activeColumns={activeColumns}
          selectedSkus={selectedSkus}
          selectedSet={selectedSet}
          pageAllSelected={pageAllSelected}
          loading={dataQuery.isLoading && !data}
          error={dataQuery.isError && !data ? dataQuery.error : null}
          hasData={Boolean(data)}
          isFetching={dataQuery.isFetching}
          onRefresh={() => void dataQuery.refetch()}
          search={search}
          onSearchChange={setSearch}
          onAddToBasket={addSelectedToBasket}
          onCreateLadder={createLadderFromSelection}
          onClearSelection={() => setSelectedBySku({})}
          onResetConfig={resetConfig}
          onToggleRow={toggleRow}
          onTogglePage={togglePage}
          onPrevPage={() => setPage(Math.max(1, currentPage - 1))}
          onNextPage={() => setPage(Math.min(totalPages, currentPage + 1))}
          basketCount={basket.count}
        />
      </div>
    </div>
  )
}
