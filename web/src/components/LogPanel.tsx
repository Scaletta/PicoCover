import { useState } from 'react'
import { Button, Card, CardBody, CardHeader } from '@heroui/react'
import { downloadBlob } from '../lib/download'

type LogPanelProps = {
  logs: string[]
  showLogs: boolean
  onClose: () => void
}

export default function LogPanel({ logs, showLogs, onClose }: LogPanelProps) {
  const [copyLabel, setCopyLabel] = useState('Copy')

  if (!showLogs) return null

  const copyLogs = async () => {
    try {
      await navigator.clipboard.writeText(logs.join('\n'))
      setCopyLabel('Copied')
    } catch {
      setCopyLabel('Copy failed')
    }
    setTimeout(() => setCopyLabel('Copy'), 2000)
  }

  const saveLogs = () => {
    downloadBlob(new Blob([logs.join('\n') + '\n'], { type: 'text/plain' }), 'picocover-log.txt')
  }

  return (
    <div className="fixed inset-x-4 bottom-20 max-w-4xl mx-auto z-40">
      <Card className="bg-gray-900 border border-gray-700 shadow-2xl">
        <CardHeader className="border-b border-gray-700 flex justify-between items-center">
          <p className="text-sm font-mono text-gray-300">📋 Activity Log</p>
          <div className="flex items-center gap-1">
            <Button size="sm" variant="light" onClick={copyLogs} className="text-gray-300 hover:text-white">
              {copyLabel}
            </Button>
            <Button size="sm" variant="light" onClick={saveLogs} className="text-gray-300 hover:text-white">
              Save
            </Button>
            <Button
              size="sm"
              isIconOnly
              variant="light"
              aria-label="Close"
              onClick={onClose}
              className="text-gray-400 hover:text-gray-200"
            >
              ✕
            </Button>
          </div>
        </CardHeader>
        <CardBody className="max-h-64 overflow-y-auto">
          {logs.length === 0 ? (
            <p className="text-gray-500 text-sm text-center py-4">No activity yet</p>
          ) : (
            logs.map((log, idx) => (
              <p key={idx} className={`text-xs font-mono mb-1 ${
                log.includes('SUCCESS') ? 'text-green-400' : 
                log.includes('ERROR') ? 'text-red-400' : 
                'text-gray-400'
              }`}>
                {log}
              </p>
            ))
          )}
        </CardBody>
      </Card>
    </div>
  )
}
