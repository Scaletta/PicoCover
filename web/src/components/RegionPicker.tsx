type RegionPickerProps = {
  selected: string[]
  onChange: (regions: string[]) => void
}

const REGIONS = [
  { code: 'EN', name: 'English (Europe)' },
  { code: 'US', name: 'USA' },
  { code: 'JA', name: 'Japan' },
  { code: 'FR', name: 'French' },
  { code: 'DE', name: 'German' },
  { code: 'IT', name: 'Italian' },
  { code: 'ES', name: 'Spanish' },
  { code: 'NL', name: 'Dutch' },
  { code: 'PT', name: 'Portuguese' },
]

export default function RegionPicker({ selected, onChange }: RegionPickerProps) {
  const toggle = (code: string) => {
    onChange(selected.includes(code) ? selected.filter(item => item !== code) : [...selected, code])
  }

  return (
    <div className="space-y-2">
      <p className="font-semibold">🌍 Preferred cover regions</p>
      <p className="text-sm text-gray-600 dark:text-gray-400">
        Optional. Click them in the order they should be tried. Otherwise the region of each game comes first.
      </p>
      <div className="flex flex-wrap justify-center gap-2">
        {REGIONS.map(({ code, name }) => {
          const position = selected.indexOf(code)
          const isSelected = position >= 0
          return (
            <button
              key={code}
              type="button"
              aria-pressed={isSelected}
              onClick={() => toggle(code)}
              className={`px-3 py-1 rounded-full border text-sm cursor-pointer transition-colors ${
                isSelected
                  ? 'bg-blue-600! border-blue-600! text-white'
                  : 'border-gray-600! hover:border-blue-500!'
              }`}
            >
              {isSelected ? `${position + 1}. ${name}` : name}
            </button>
          )
        })}
      </div>
    </div>
  )
}
