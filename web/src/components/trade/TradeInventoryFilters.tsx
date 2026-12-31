import { SearchInput } from '../ui/SearchInput'
import { Select } from '../ui/Select'

interface TradeInventoryFiltersProps {
  search: string
  setSearch: (value: string) => void
  statusFilter: string
  setStatusFilter: (value: string) => void
  sort: string
  setSort: (value: string) => void
}

export function TradeInventoryFilters({
  search,
  setSearch,
  statusFilter,
  setStatusFilter,
  sort,
  setSort,
}: TradeInventoryFiltersProps) {
  return (
    <>
      <SearchInput
        value={search}
        onChange={setSearch}
        placeholder="Search inventory…"
        aria-label="Search your inventory"
        inputSize="sm"
      />
      <div className="grid grid-cols-2 gap-1.5">
        <Select
          aria-label="Filter inventory status"
          size="sm"
          value={statusFilter}
          onChange={setStatusFilter}
          options={[
            { value: 'all', label: 'All items' },
            { value: 'available', label: 'Available' },
            { value: 'locked', label: 'Locked on Vault/Trade' },
            { value: 'listed', label: 'Listed' },
          ]}
        />
        <Select
          aria-label="Sort inventory"
          size="sm"
          value={sort}
          onChange={setSort}
          options={[
            { value: 'value_desc', label: 'Value high → low' },
            { value: 'value_asc', label: 'Value low → high' },
            { value: 'name', label: 'Name A–Z' },
          ]}
        />
      </div>
    </>
  )
}
