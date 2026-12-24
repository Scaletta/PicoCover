import { Button, Card, CardBody, Checkbox } from '@heroui/react'
import RegionPicker from '../RegionPicker'

export type CoverOptions = {
  includeGba: boolean
  gbaIcons: boolean
  regions: string[]
}

type WelcomeStepProps = {
  isSupported: boolean
  options: CoverOptions
  onOptionsChange: (options: CoverOptions) => void
  onStart: () => void
}

export default function WelcomeStep({ isSupported, options, onOptionsChange, onStart }: WelcomeStepProps) {
  return (
    <div className="text-center space-y-6">
      <div className="text-6xl mb-4">🎮</div>
      <h2 className="text-2xl font-bold">Welcome to PicoCover!</h2>
      <div className="space-y-2 max-w-2xl mx-auto">
        <p className="text-gray-700 dark:text-gray-200 text-lg font-medium">
          Instantly transform your Nintendo DS & Game Boy Advance collection
        </p>
        <p className="text-gray-600 dark:text-gray-400 text-base">
          Automatically discover, fetch, and convert cover art from our curated database.<br /> Get perfectly formatted covers for Pico Launcher in seconds.
        </p>
      </div>

      {!isSupported && (
        <Card className="bg-yellow-50 border-2 border-yellow-200">
          <CardBody className="text-center py-4">
            <p className="text-yellow-800 font-semibold mb-2">⚠️ Limited Browser Support</p>
            <p className="text-yellow-700 text-sm">
              Your browser doesn't support folder access. You can still continue and export a ZIP.
            </p>
          </CardBody>
        </Card>
      )}

      <Card className="bg-blue-50 border-2 border-blue-200">
        <CardBody className="text-center py-4">
          <p className="text-blue-800 font-semibold mb-2">🧪 GBA Coverage Beta</p>
          <p className="text-blue-700 text-sm mb-3">
            Game Boy Advance cover support is still in beta. Most titles are available, but some may not have covers yet.
          </p>
          <div className="flex flex-wrap justify-center gap-x-6 gap-y-2">
            <Checkbox
              isSelected={options.includeGba}
              onChange={(e) => onOptionsChange({ ...options, includeGba: e.target.checked })}
              className="text-blue-700"
            >
              <span className="text-blue-700 font-medium">Include GBA games</span>
            </Checkbox>
            <Checkbox
              isSelected={options.includeGba && options.gbaIcons}
              isDisabled={!options.includeGba}
              onChange={(e) => onOptionsChange({ ...options, gbaIcons: e.target.checked })}
              className="text-blue-700"
            >
              <span className="text-blue-700 font-medium">Create GBA icons from the covers</span>
            </Checkbox>
          </div>
        </CardBody>
      </Card>

      <RegionPicker
        selected={options.regions}
        onChange={(regions) => onOptionsChange({ ...options, regions })}
      />

      <Button 
        size="lg"
        color="primary"
        className="bg-gradient-to-r from-blue-600 to-purple-600 text-white font-semibold px-8"
        onClick={() => onStart()}
      >
        Get Started →
      </Button>
    </div>
  )
}
