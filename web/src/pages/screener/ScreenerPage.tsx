import { PageShell } from '../../components/layout/PageShell'
import { PageLoadingState } from '../../components/ui/States'
import { ScreenerColumnsPanel } from '../../components/screener/ScreenerColumnsPanel'
import { ScreenerHero } from '../../components/screener/ScreenerHero'
import { ScreenerConditionsPanel } from '../../components/screener/ScreenerConditionsPanel'
import { ScreenerResults } from '../../components/screener/ScreenerResults'
import { ScreenerSavedScreensPanel } from '../../components/screener/ScreenerSavedScreensPanel'
import { PAGE_SIZE, useScreenerPage } from './useScreenerPage'

export function ScreenerPage() {
  const {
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
  } = useScreenerPage()

  if (me.isLoading && !me.data) {
    return (
      <PageShell width="wide">
        <PageLoadingState label="Loading screener…" count={6} />
      </PageShell>
    )
  }

  const marketCount = settledData?.market_count ?? 0
  const consensusCount = settledData?.consensus_count ?? 0
  const fetchedAt = settledData?.world_time_ms ?? 0

  return (
    <PageShell width="wide" className="overflow-x-clip">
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
            rowsCount={settledData?.market_count ?? 0}
            updateConfig={updateConfig}
            addCondition={addCondition}
            updateCondition={updateCondition}
            removeCondition={removeCondition}
            resetConfig={resetConfig}
            validationError={configValidationError}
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
            screenValidationErrors={screenValidationErrors}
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
          rowsCount={settledData?.market_count ?? 0}
          currentPage={currentPage}
          totalPages={totalPages}
          pageSize={PAGE_SIZE}
          pageRows={pageRows}
          activeColumns={activeColumns}
          selectedSkus={selectedSkus}
          selectedSet={selectedSet}
          pageAllSelected={pageAllSelected}
          loading={!hasCurrentPageData && dataQuery.isFetching && !dataQuery.isError}
          error={dataQuery.isError ? dataQuery.error : null}
          hasData={hasCurrentPageData}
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
    </PageShell>
  )
}
